.PHONY: dev api web build test bench lint fmt

dev:
	./scripts/dev.sh

api:
	cargo run --release -p wayforge-api

web:
	npm --prefix web run dev

build:
	cargo build --release --workspace
	npm --prefix web run build

test:
	cargo test --workspace

bench:
	cargo bench --workspace
	cargo run --release -p wayforge-core --example bench_metrics

lint:
	cargo fmt --all -- --check
	cargo clippy --workspace --all-targets -- -D warnings
	npm --prefix web run lint

fmt:
	cargo fmt --all
