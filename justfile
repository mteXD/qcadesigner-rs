set positional-arguments

# Launch the desktop app with the example wire circuit.
default: run

# Launch the desktop app, optionally opening a different circuit.
run circuit="examples/wire.qca":
    cargo run --release --features gui --bin qca-gui -- "$1"

# Run the command-line app with arbitrary arguments.
cli *args:
    cargo run --release --bin qca -- "$@"
