// SPDX-License-Identifier: MIT
//! `vbwarioland`: the program (the work is in the library, which Android loads as `libmain.so`).

fn main() -> std::process::ExitCode {
    vbwarioland::main()
}
