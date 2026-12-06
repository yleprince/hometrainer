// What the trainer is told in SIM mode (spec §4): the real grade × the rider's trainer
// difficulty, plus the gear offset (gears.js), clamped to ±15 %, sent only when it
// changes by ≥ 0.2 % or every 5 s. The virtual speed always uses the real grade.

export const MAX_TRAINER_GRADE_PERCENT = 15;
export const MIN_GRADE_CHANGE_PERCENT = 0.2;
export const RESEND_MS = 5000;

/** The grade sent to the trainer, rounded to the FTMS resolution (0.01 %). */
export function trainerGrade(realGradePercent, difficulty, offsetPercent = 0) {
  const g = Math.min(
    MAX_TRAINER_GRADE_PERCENT,
    Math.max(-MAX_TRAINER_GRADE_PERCENT, realGradePercent * difficulty + offsetPercent),
  );
  return Math.round(g * 100) / 100 || 0; // no -0
}

/** Decides when a new grade is worth a Control Point write. */
export class GradeSender {
  constructor() {
    this.reset();
  }

  /** Forget the last grade (after a reconnect the trainer needs it again). */
  reset() {
    this.lastGrade = null;
    this.lastSentMs = -Infinity;
  }

  due(grade, nowMs) {
    return (
      this.lastGrade === null ||
      Math.abs(grade - this.lastGrade) >= MIN_GRADE_CHANGE_PERCENT - 1e-9 ||
      nowMs - this.lastSentMs >= RESEND_MS
    );
  }

  sent(grade, nowMs) {
    this.lastGrade = grade;
    this.lastSentMs = nowMs;
  }
}
