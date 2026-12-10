set shell := ["bash", "-uc"]

ci: lint audit doc test

lint: fmt clippy typos

fmt:
    cargo fmt --check

[positional-arguments]
check *args:
    cargo check --all-targets --all-features "$@"

[positional-arguments]
clippy *args:
    cargo clippy --all-targets --all-features "$@"

[positional-arguments]
test *args:
    cargo test --all-features "$@"

[positional-arguments]
doc *args:
    cargo doc --no-deps --all-features "$@"

audit:
    cargo audit

typos:
    typos
