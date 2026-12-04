# Developer tasks. Install `just` with `brew install just` (or `apt install just`).

tailwind := ".tools/tailwindcss"

# List the recipes.
default:
    @just --list

# Download the pinned Tailwind CLI and daisyUI plugin (no Node/npm).
tools:
    ./scripts/fetch-tools.sh

# Build the minified stylesheet into static/css/app.css.
css: tools
    {{tailwind}} --input styles/app.css --output static/css/app.css --minify

# Rebuild the stylesheet whenever a template or style changes.
css-watch: tools
    {{tailwind}} --input styles/app.css --output static/css/app.css --watch

# Build the stylesheet, then run the server on http://localhost:8005.
dev: css
    cargo run

# Run the front-end module tests (needs Node 22+; no package.json, no dependencies).
test-js:
    node --test 'tests/js/*.test.mjs'

# Run the tests and clippy, as every commit should pass them (plus the JS tests when
# Node is installed).
check:
    cargo test
    cargo clippy --all-targets -- -D warnings
    if command -v node >/dev/null; then just test-js; else echo "node not found: JS tests skipped"; fi
