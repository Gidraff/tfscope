CARGO ?= cargo

.PHONY: help format format-check check test build release run demo clean ci

help:
	@printf '%s\n' \
		'Usage: make <target>' \
		'  format       Format Rust source with rustfmt' \
		'  format-check  Check Rust formatting without changing files' \
		'  check        Type-check all targets' \
		'  test         Run unit and integration tests' \
		'  build        Build the debug binary' \
		'  release      Build the optimized binary' \
		'  run          Run the program (ARGS="--demo" for sample data)' \
		'  demo         Run with the built-in Terraform fixture' \
		'  ci           Run formatting check, tests, and release build' \
		'  clean        Remove Cargo build artifacts'

format:
	$(CARGO) fmt --all

format-check:
	$(CARGO) fmt --all -- --check

check:
	$(CARGO) check --locked --all-targets

test:
	$(CARGO) test --locked

build:
	$(CARGO) build --locked

release:
	$(CARGO) build --locked --release

run:
	$(CARGO) run --locked -- $(ARGS)

demo:
	$(CARGO) run --locked -- --demo

ci: format-check test release

clean:
	$(CARGO) clean
