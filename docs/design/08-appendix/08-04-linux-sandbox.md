# Record of the Linux sandbox study

This appendix records the study of how to implement unreadable locations and protected paths inside writable roots (`.git` and `.benitoiteh`) on Linux. The designer decided on 2026-10-17. The decisions are written in [OS sandbox](../03-safety/03-02-sandbox.md), "How the sandbox is applied" and "Linux filesystem view", and in [Security model](../03-safety/03-01-security-model.md), "Scope of guarantees on Linux".

## Original conditions and candidates

The design document of 2026-10-16 set the following conditions that the Linux form had to satisfy.

- Unreadable locations are hidden so that the read itself fails.
- At any depth under a writable root, protected paths are protected, and creating one that does not exist yet, renaming one to another name and recreating it with the same name, and creating `.git` as a file (a `gitdir:` line) are also refused. Names are compared ASCII case-insensitively.

The candidates were a form that rebuilds the visible tree with user and mount namespaces, and a form that narrows the rules to what Landlock can express. The prototype had adopted a policy of using only Landlock and seccomp, on the grounds that bubblewrap is an external program. For the prototype to create namespaces on its own, it needs an `unsafe` function of `rustix` (`unshare_unsafe`).

macOS's Seatbelt can satisfy these conditions with regular expression rules. This was confirmed on 2026-10-17 (03-02, "Policy elements").

## Results of the Landlock-only prototype

We built the Landlock-only form. On 2026-10-17, we confirmed it with tests inside rootless podman on x86_64 Linux 7.2.9 (Landlock ABI version 10). The findings are as follows.

- **Unreadable locations**: They could be hidden by giving the read right to each subtree that does not contain an unreadable location, walking from the root. However, the directories that are ancestors of an unreadable location can no longer be listed.
- **Protected paths**: They could be protected only by giving the right to update existing regular files inside a writable root. Giving the right to create files in a directory allows creation at any depth under it with any name, so creating a `.git` that does not exist yet is also permitted. In this form, it is impossible to create new files and directories in a writable root (including the session temp directory), delete them, or write to a temporary file and rename it. The rules are added to each existing file, so a project with many files also has many rules.
- **An error found**: The first implementation of the prototype used the `landlock` crate's `AccessFs::from_read` for the read rule. This function also includes the execute right, so a program in a readable location could be started even if it was not in the list of programs allowed to execute. We specified in 03-02 that the read rule does not include the execute right.

In this form, a script for which `File.Write` was confirmed in restricted mode cannot create a new output file. Normal-mode shell commands (`mkdir`, compilers that produce output, `npm install`, and programs that write to a temporary file and then rename it to save) also do not work. We judged that it is not practically usable as a sandbox.

This limitation comes from the nature of Landlock rules, not from an error in how the prototype was built. Landlock rules are a list of permissions only, and one rule covers everything under a directory. An exception cannot be made by name ([Landlock documentation](https://docs.kernel.org/userspace-api/landlock.html)).

## Revisiting the conditions

The designer asked whether the conditions for protected paths themselves were too strong. The points examined are as follows.

- The reason to protect `.git` is that if hooks and `config` (`core.hooksPath`, `core.fsmonitor`, and so on) are written, a program runs outside the sandbox when the user later uses git. The contents of `.git` do not appear in `git diff` or `git status`, so the user cannot notice it in review. This reason strongly supports protecting an existing `.git`.
- The same kind of danger exists outside `.git`. If a program inside the sandbox can write to the project, it can plant something in what the user later runs: a `Makefile`, `package.json` scripts, `build.rs`, a `.cargo/config.toml` runner, `.envrc`, an editor setting, and so on. Protecting only `.git`, at any depth and whether absent or not, cannot close the whole danger of "run outside the sandbox later".
- A newly created nested `sub/.git` appears in the outer repository's `git status` as an untracked directory.
- In restricted mode, a script can write to the project only when the user confirmed `File.Write`.
- As described in the next section, none of the harnesses examined satisfied all three of "at any depth", "even if absent", and "case-insensitively".

## How other harnesses are built

We confirmed the source of the following commits by reading shallow copies on 2026-10-17. We did not build or run them.

| Harness | Repository | Commit |
|---|---|---|
| Codex CLI | <https://github.com/openai/codex> | `859bbc87fc80c18a72e08b181e301ddb4f8dabea` (2026-10-16) |
| Claude Code sandbox-runtime | <https://github.com/anthropic-experimental/sandbox-runtime> | `626a59671ee2be556d70a290a8036224be996193` (2026-10-16) |
| Gemini CLI | <https://github.com/google-gemini/gemini-cli> | `ed96faedfd5571f055c44f2c9509d62321d1138d` (2026-10-16) |
| DeepSeek Harness | <https://github.com/deepseek-ai/deepseek-harness> | `1517a4dbca0a2789ff1d41ba439600f8547d23fa` (2026-10-16) |

We also read Claude Code's sandbox documentation (<https://code.claude.com/docs/en/sandboxing>) on 2026-10-17.

| Harness | Linux mechanism | `.git` that does not exist yet | Nested `.git` | Name comparison |
|---|---|---|---|---|
| Codex CLI | bubblewrap and seccomp | Block directly under the root of a writable root | Do not protect | Case-sensitive |
| Claude Code sandbox-runtime | bubblewrap and seccomp | Do not block (so as not to prevent `git init`) | Protect existing ones found down to depth 3 | Case-insensitive |
| Gemini CLI | bubblewrap (per-tool sandbox; not used by default) | Create an empty `.git` before the run, then make it read-only | Do not protect | — |
| DeepSeek Harness | bubblewrap or Landlock | Do not protect | Do not protect | — |

### Codex CLI

- **Mechanism**: bubblewrap creates the namespaces and the filesystem view. The program that restarts itself inside applies `no_new_privs` and seccomp (`codex-rs/linux-sandbox/src/bwrap.rs`).
- **Obtaining bubblewrap**: Use `bwrap` on `PATH` that is outside the working directory; if it is absent, use the bundled `codex-resources/bwrap` and show a warning at startup (`codex-rs/linux-sandbox/README.md`).
- **Landlock**: Used only with the hidden option (`--use-legacy-landlock`). Policies that restrict the filesystem refuse with `filesystem-restricted execution requires bubblewrap to isolate app-server sockets` (`codex-rs/linux-sandbox/src/linux_run_main.rs`). The Landlock rules of the old path have no exclusion for protected paths.
- **Protected names and comparison**: The protected names are `.git`, `.agents`, `.codex`, and `.aws`, and only those directly under the root are protected for each writable root. Names are compared by exact match (`PROTECTED_METADATA_PATH_NAMES` in `codex-rs/protocol/src/permissions.rs`).
- **When it already exists**: Overlay it read-only (`--ro-bind`). If `.git` is a file with a `gitdir:` line, overlay the destination too.
- **When it does not exist yet**: Mount an empty read-only directory with `--perms 555 --tmpfs <location> --remount-ro <location>`. A mount location created outside the sandbox is removed after the run if it remains empty. For sandboxes that run side by side, keep the list of created locations in a file with a lock (`codex-rs/linux-sandbox/src/linux_run_main.rs`).
- **Symbolic links inside a writable root**: If a path leading to a protected path contains one, fail without creating the sandbox. This is because even if the link's current destination is covered, a process inside can replace the link (`codex-rs/linux-sandbox/src/bwrap.rs`).
- **Unreadable locations**: Cover directories with a tmpfs with mode 000, and files with an empty file with mode 000 (`--ro-bind-data`).

### Claude Code sandbox-runtime

- **Mechanism**: Use bubblewrap and an in-house seccomp helper. The helper denies creation of Unix domain sockets and `io_uring`, and also denies the calls that create namespaces and `mount` (`vendor/seccomp-src/`, `README.md`). The README explains that all Linux write denials are read-only bind mounts, and that a mount protects only inside the namespace that created it, so the commands inside must not be allowed to create a namespace.
- **Landlock**: Do not use it.
- **When bubblewrap is absent**: Show it as an error (`src/linux-sandbox-utils.ts`). Claude Code's documentation explains that specifying `failIfUnavailable` prevents startup when bubblewrap and so on are absent.
- **Locations denied by default**: Shell startup files, `.gitconfig`, `.vscode`, `.idea`, and so on (`src/sandbox-utils.ts`). `.git` is excluded from the list because git operations need to write it, and only `hooks` and `config` inside it are denied.
- **`.git` that does not exist yet**: Do not block it. The source comment says that mounting on `.git` prevents `git init` from creating it (`src/linux-sandbox-utils.ts`). Claude Code's documentation explains that it removes `HEAD`, `objects`, and `refs` (the form of a bare repository) that appeared at the root of the working directory during the run. This processing is not in the public source.
- **Nested repositories**: Search with ripgrep for those that have `HEAD` down to depth 3 (1 to 10 in settings), and compare case-insensitively.
- **Renaming**: Mount the directories between a protected path and the root of a writable root onto themselves to refuse renaming and deletion (`src/linux-sandbox-utils.ts`).

### Gemini CLI

- **Mechanism**: The main isolation is a container that runs the whole process (docker, podman, gVisor, lxc) or macOS's Seatbelt. There is also a per-tool bubblewrap sandbox (`security.toolSandboxing`), but it is not used by default.
- **Landlock**: Do not use it.
- **seccomp**: Deny only `ptrace` and calls of a different CPU architecture.
- **Protected files**: Treat `.git`, `.gitignore`, and `.geminiignore` as "protected files". If absent, actually create them before the run and then overlay them read-only (`ensureGovernanceFilesExist` in `packages/core/src/sandbox/linux/LinuxSandboxManager.ts`). Only those directly under the root of the work are protected.
- **Exception for git commands**: When the command string contains `git`, make all of `.git` writable (the same file).

### DeepSeek Harness

- **Mechanism**: Try bubblewrap; if it cannot be used, use the statically linked Landlock startup helper (up to ABI version 5); if neither can be used, refuse to run (`packages/sandbox/sandbox-local/src/index.ts`).
- **Limited range**: File writes only. There is no mechanism to protect `.git`, no unreadable locations, and no network restriction. The documentation explains this too (`packages/shell/bash-sandbox/README.md`).

### Summary

None of the harnesses examined expressed protected paths inside writable roots with Landlock. Landlock is used only by DeepSeek Harness's fallback path and Codex CLI's old path. Codex CLI does not use Landlock in policies that have protected paths.

## Designs considered

| Form | Protectable range | Cost | Handling |
|---|---|---|---|
| Landlock only (the form tried) | The original conditions | Cannot create new files in a writable root | Do not adopt |
| Landlock only, with rights given per child directly under the root (a candidate in the work document) | Protected paths directly under the root | Cannot create new files directly under the root. A nested `.git` can be created | Do not adopt |
| `benitoiteh` creates the namespace | The same level as Codex CLI | Requires an `unsafe` exception. Reimplements part of bubblewrap | Do not adopt |
| bubblewrap installed by the user | The same level as Codex CLI | Requires installation by the user. Without it, restricted mode does not work on Linux | Adopt |
| Bundle bubblewrap | The same level as Codex CLI | Increases what is distributed and the version management. The prototype does not create release packages | Do not adopt. If distributing after the prototype, examine it again |
| Remove Linux restricted mode from the prototype's scope | — | Restricted mode cannot be confirmed on Linux | Do not adopt |

## Decisions

On 2026-10-17, the designer decided to align the conditions for protected paths with Codex CLI's level. The decisions are as follows.

- **Linux conditions**: Protect `.git` and `.benitoiteh` directly under the root of a writable root whether they exist or not. For deeper locations, protect only those that already exist when the child process is started. The search depth is 3, following the default of Claude Code's sandbox-runtime.
- **macOS conditions**: Keep the current Seatbelt rules (at any depth, even if absent, case-insensitively).
- **Tool rules**: The LLM tools (`write` and `edit`) do not write to protected paths at any depth on any OS.
- **Linux mechanism**: Create mounts with bubblewrap installed by the user. On top of that, use Landlock to limit the programs that can be started, and use seccomp to deny sockets and so on.

This decision narrows the properties of protected paths on Linux compared with macOS. The narrowed range is written in 03-01, "Scope of guarantees on Linux", and shown by `doctor` and by the display at restricted-mode startup.
