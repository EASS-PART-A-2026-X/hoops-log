#!/bin/sh
# Make rust/equiv/.venv, install the tools, and build the Rust core into it.
# Needs: uv, and a Rust toolchain (PATH must contain ~/.cargo/bin).
set -e
cd "$(dirname "$0")"
[ -d .venv ] || uv venv --python 3.14 -q .venv
uv pip install -q --python .venv/bin/python -r requirements.txt
(cd ../core-py && VIRTUAL_ENV="$(cd ../equiv && pwd)/.venv" ../equiv/.venv/bin/maturin develop --release -q)
.venv/bin/python -c "import hoops_core_py; print('built:', hoops_core_py.zone_of(25.0, 6.0))"
