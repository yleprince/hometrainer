//! Profile settings: weights (for the virtual speed), FTP and trainer difficulty.

use askama::Template;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use axum::{Form, Router, routing::get};
use serde::Deserialize;

use crate::AppState;
use crate::auth::CurrentUser;
use crate::render::{internal_error, render, render_status};

pub fn router() -> Router<AppState> {
    Router::new().route("/settings", get(settings_page).post(save_settings))
}

/// The form fields as typed (kept as text so a bad value is shown back as is).
#[derive(Deserialize, Default)]
pub struct ProfileForm {
    #[serde(default)]
    weight_kg: String,
    #[serde(default)]
    bike_weight_kg: String,
    #[serde(default)]
    ftp_w: String,
    /// Percent, 0 to 100.
    #[serde(default)]
    sim_difficulty: String,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Profile {
    pub(crate) weight_kg: Option<f64>,
    pub(crate) bike_weight_kg: f64,
    pub(crate) ftp_w: Option<i64>,
    /// 0.0 to 1.0.
    pub(crate) sim_difficulty: f64,
}

#[derive(Debug, Default)]
struct FieldErrors {
    weight_kg: Option<&'static str>,
    bike_weight_kg: Option<&'static str>,
    ftp_w: Option<&'static str>,
    sim_difficulty: Option<&'static str>,
}

impl FieldErrors {
    fn any(&self) -> bool {
        self.weight_kg.is_some()
            || self.bike_weight_kg.is_some()
            || self.ftp_w.is_some()
            || self.sim_difficulty.is_some()
    }
}

#[derive(Template)]
#[template(path = "settings.html")]
struct SettingsPage {
    user: CurrentUser,
    form: ProfileForm,
    errors: FieldErrors,
    saved: bool,
}

/// Just the form, swapped in place by htmx.
#[derive(Template)]
#[template(path = "settings.html", block = "form")]
struct SettingsForm {
    form: ProfileForm,
    errors: FieldErrors,
    saved: bool,
}

impl ProfileForm {
    fn from_profile(p: &Profile) -> Self {
        Self {
            weight_kg: p.weight_kg.map(|w| w.to_string()).unwrap_or_default(),
            bike_weight_kg: p.bike_weight_kg.to_string(),
            ftp_w: p.ftp_w.map(|f| f.to_string()).unwrap_or_default(),
            sim_difficulty: ((p.sim_difficulty * 100.0).round() as i64).to_string(),
        }
    }

    fn parse(&self) -> Result<Profile, FieldErrors> {
        let mut errors = FieldErrors::default();
        let weight_kg = match optional_number(&self.weight_kg, 30.0, 250.0) {
            Ok(weight) => weight,
            Err(()) => {
                errors.weight_kg = Some("Enter a weight between 30 and 250 kg.");
                None
            }
        };
        let bike_weight_kg = match optional_number(&self.bike_weight_kg, 3.0, 40.0) {
            Ok(Some(weight)) => weight,
            _ => {
                errors.bike_weight_kg = Some("Enter a bike weight between 3 and 40 kg.");
                0.0
            }
        };
        let ftp_w = match optional_number(&self.ftp_w, 50.0, 700.0) {
            Ok(None) => None,
            Ok(Some(ftp)) if ftp.fract() == 0.0 => Some(ftp as i64),
            _ => {
                errors.ftp_w = Some("Enter an FTP between 50 and 700 W (whole watts).");
                None
            }
        };
        let sim_difficulty = match optional_number(&self.sim_difficulty, 0.0, 100.0) {
            Ok(Some(percent)) => percent / 100.0,
            _ => {
                errors.sim_difficulty = Some("Pick a difficulty between 0 and 100 %.");
                0.0
            }
        };

        if errors.any() {
            return Err(errors);
        }
        Ok(Profile {
            weight_kg,
            bike_weight_kg,
            ftp_w,
            sim_difficulty,
        })
    }
}

/// Empty -> `Ok(None)`; a number within `min..=max` -> `Ok(Some(n))`. Accepts a decimal comma.
fn optional_number(raw: &str, min: f64, max: f64) -> Result<Option<f64>, ()> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    match raw.replace(',', ".").parse::<f64>() {
        Ok(n) if n.is_finite() && (min..=max).contains(&n) => Ok(Some(n)),
        _ => Err(()),
    }
}

pub(crate) async fn load_profile(state: &AppState, user_id: i64) -> Result<Profile, sqlx::Error> {
    let (weight_kg, bike_weight_kg, ftp_w, sim_difficulty) = sqlx::query_as(
        "SELECT weight_kg, bike_weight_kg, ftp_w, sim_difficulty FROM users WHERE id = ?",
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await?;
    Ok(Profile {
        weight_kg,
        bike_weight_kg,
        ftp_w,
        sim_difficulty,
    })
}

async fn settings_page(State(state): State<AppState>, user: CurrentUser) -> Response {
    match load_profile(&state, user.id).await {
        Ok(profile) => render(&SettingsPage {
            user,
            form: ProfileForm::from_profile(&profile),
            errors: FieldErrors::default(),
            saved: false,
        }),
        Err(err) => internal_error(err),
    }
}

async fn save_settings(
    State(state): State<AppState>,
    user: CurrentUser,
    headers: HeaderMap,
    Form(form): Form<ProfileForm>,
) -> Response {
    let htmx = headers.contains_key("hx-request");
    let respond = |status: StatusCode, form: ProfileForm, errors: FieldErrors, saved: bool| {
        if htmx {
            render_status(
                status,
                &SettingsForm {
                    form,
                    errors,
                    saved,
                },
            )
        } else {
            render_status(
                status,
                &SettingsPage {
                    user: user.clone(),
                    form,
                    errors,
                    saved,
                },
            )
        }
    };

    let profile = match form.parse() {
        Ok(profile) => profile,
        Err(errors) => return respond(StatusCode::UNPROCESSABLE_ENTITY, form, errors, false),
    };
    let updated = sqlx::query(
        "UPDATE users SET weight_kg = ?, bike_weight_kg = ?, ftp_w = ?, sim_difficulty = ?
         WHERE id = ?",
    )
    .bind(profile.weight_kg)
    .bind(profile.bike_weight_kg)
    .bind(profile.ftp_w)
    .bind(profile.sim_difficulty)
    .bind(user.id)
    .execute(&state.db)
    .await;
    if let Err(err) = updated {
        return internal_error(err);
    }
    respond(
        StatusCode::OK,
        ProfileForm::from_profile(&profile),
        FieldErrors::default(),
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(weight: &str, bike: &str, ftp: &str, difficulty: &str) -> ProfileForm {
        ProfileForm {
            weight_kg: weight.into(),
            bike_weight_kg: bike.into(),
            ftp_w: ftp.into(),
            sim_difficulty: difficulty.into(),
        }
    }

    #[test]
    fn parses_a_full_profile() {
        assert_eq!(
            form("72,5", " 8.4 ", "250", "75").parse().unwrap(),
            Profile {
                weight_kg: Some(72.5),
                bike_weight_kg: 8.4,
                ftp_w: Some(250),
                sim_difficulty: 0.75,
            }
        );
    }

    #[test]
    fn weight_and_ftp_are_optional() {
        let p = form("", "9", "", "50").parse().unwrap();
        assert_eq!((p.weight_kg, p.ftp_w), (None, None));
    }

    #[test]
    fn reports_every_bad_field() {
        let errors = form("12", "", "250.5", "120").parse().err().unwrap();
        assert!(errors.weight_kg.is_some());
        assert!(errors.bike_weight_kg.is_some(), "bike weight is required");
        assert!(errors.ftp_w.is_some(), "FTP must be whole watts");
        assert!(errors.sim_difficulty.is_some());
    }

    #[test]
    fn round_trips_through_the_form() {
        let p = Profile {
            weight_kg: Some(75.0),
            bike_weight_kg: 9.0,
            ftp_w: None,
            sim_difficulty: 0.35,
        };
        let f = ProfileForm::from_profile(&p);
        assert_eq!(
            (
                f.weight_kg.as_str(),
                f.bike_weight_kg.as_str(),
                f.ftp_w.as_str(),
                f.sim_difficulty.as_str()
            ),
            ("75", "9", "", "35")
        );
        assert_eq!(f.parse().unwrap(), p);
    }
}
