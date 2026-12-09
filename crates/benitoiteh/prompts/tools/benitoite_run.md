Run a Benitoite script or project in the sandbox after benitoiteh inspects the effects of `main` and asks the user to confirm them.
Check it with benitoite_check first. You do not choose the allowed effects: benitoiteh passes `--allow-effects` from the inspection report.
`path` is a .bnt file or a project directory. A directory runs `main.bnt` with `package.bnt` settings and dependencies. A .bnt file is a single-file entry: it does not read an adjacent `package.bnt` and cannot use dependencies. `package.bnt` itself cannot be run.
The tool registers `{work}` as the harness project and `{tmp}` as a fresh directory for this run. It does not register `{secrets}`; a script that needs a secret base stops with R0302.
Pass script arguments in `args` and standard input in `stdin` (empty otherwise). `timeout` is in seconds (default 120, max 600).
