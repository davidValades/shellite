# Where this comes from

Shellite's file manager is a modified version of `rust-explorer` from [WinRust](https://github.com/HuhDept/WinRust), by HuhDept and
its contributors, under the MIT or the Apache 2.0 licence, as you like. Both are next to this file. Our changes to it are under the same two licences.

It started at commit `c0e43e7e3265e25e5a0f1e798599c0c5d8b65306`. The folders are laid out as they are there, so a later change of theirs can come
along:

    git diff c0e43e7 <newer> -- common plugins/rust-explorer assets/icons/explorer > theirs.patch     # in WinRust
    git apply --3way --directory=files theirs.patch                                                    # here

What is left out: every other program of WinRust, its installer and its updates.

The code is formatted by hand. Do not run `cargo fmt` on it.
