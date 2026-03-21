# Ergosphere — task runner
# Install just: https://github.com/casey/just

# List available commands
default:
    @just --list

# Run all tests
test:
    cargo test

# Run the CLI renderer
run:
    cargo run --release

# Build the WASM package
wasm:
    wasm-pack build --target web --out-dir web/pkg

# Start a local dev server on port 8000
serve: wasm
    python3 -m http.server 8000 --directory web

# Build WASM, start server, and open browser
dev: wasm
    python3 -m http.server 8000 --directory web

# Clean build artifacts
clean:
    cargo clean
    rm -rf web/pkg
