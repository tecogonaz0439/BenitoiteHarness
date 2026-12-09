---
name: benitoite
description: Write, check, and run Benitoite scripts (`.bnt`) with the `benitoite` command.
license: MIT OR Apache-2.0
metadata:
  benitoite-version: "{{benitoite-version}}"
---

<!--
How the code examples in this file are checked (tests/skill_examples.rs):
- A `benitoite` block is run, and its standard output is compared with the `output` block after it.
  A last line `exit N` in the `output` block is the expected exit code (0 when absent).
  A `stderr` block after the `output` block is the expected standard error (empty when absent).
- A `benitoite check` block is only checked; it must have no errors and no warnings.
- A `benitoite test` block is run with `benitoite test`; all its tests must pass.
- A `benitoite error` block must fail `benitoite check`, and every line of the `diagnostic` block after it must appear in the report.
- A `files` block before an example creates a file next to the script: the first line is `name: <file name>`, the rest is the content.
- Blocks with other info strings (such as `text` and `sh`) are not checked.
-->

# Benitoite

Benitoite is a statically typed functional scripting language. Scripts end in `.bnt` and are run with the `benitoite` command. The checker reports type errors and undeclared effects before anything runs; use it on every change.

## Check the version first

Run `benitoite --version` and compare the version on its first line (`benitoite X.Y.Z`) with `metadata.benitoite-version` at the top of this file. If they differ, tell the user to run `benitoite skill install` again, because this Skill describes another version of the language.

For machine-readable capabilities, run `benitoite --version=json` as the first and only argument. Require a known `schemaVersion` and the needed integer versions in `formats`; do not infer support from the release number. Unknown formats, statuses, and effect names are unsupported, not success or an empty set. Build information is a build-time self-report: `build.dirty: null` means unknown, not clean, and an omitted dirty input has provenance `notCollected`.

To read this executable's Skill without installing it, use `benitoite skill list` and `benitoite skill show references/idioms.md`. Names are case-sensitive logical names from the list, not OS paths. `--format=json` returns one `skillList` or `skillDocument` object; lengths and SHA-256 hashes describe the same rendered UTF-8 text that `install` writes, including version replacement in this file. These queries do not inspect `HOME` or installed copies. When integrating a harness or interpreting inspection JSON, read [Inspecting before execution](references/inspection.md).

## Workflow for a script

For settings or dependencies, pass the project directory instead of a file in the commands below. To check or run one file as an entry of a project rooted elsewhere, pass `--root=<directory>` to `check`, `test`, `test --check`, or `run`; the file must be under that root and outside nested package roots, and a directory cannot be combined with it. Use the same entry form for checking, inspection, and execution. A file target without `--root` ignores adjacent `package.bnt` and rejects entry `dependency` blocks. See the processor's [package contract](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/reference/benitoite.md#21-experimental-packages-and-external-functions).

1. Before writing, read `references/idioms.md` and, for every module the script uses, its file `references/stdlib/<Module>.md` (the `references/` directory is next to this file). Do not guess function names, field names, or import names; look them up there. Then write the script, starting from an example in `references/idioms.md` when one fits.
2. Run `benitoite check script.bnt` to check without executing user functions.
3. Read the diagnostics on standard error and fix the script. A diagnostic gives a code such as `E0230`; when its meaning is unclear, look the code up in `references/diagnostics.md`. For W0401, W0402, or W0404 with a local-analysis note, use [Explaining local interval warnings](references/idioms.md#explaining-local-interval-warnings) to explain the cause and its conditions before choosing a correction.
4. Repeat 2 and 3 until the check succeeds with exit status 0. Fix warnings too; they usually point at a real mistake.
5. Immediately before the confirmation in [Before running](#before-running), run `benitoite check --report=json script.bnt` once to obtain the declared effects of `main`. Require a complete single JSON object, a known `schemaVersion` and `kind: "checkReport"`, `status: "ok"`, `complete: true`, and exit status 0. Never treat a missing, partial, or failed report as an empty effect set. If it fails, return to ordinary checks while fixing the script, then obtain a fresh report before confirmation.
6. Do the confirmation in [Before running](#before-running), then run `benitoite run --allow-effects=<accepted names> script.bnt [arguments...]`, using the accepted atomic names from `aggregateEffects.expanded`. For a pure script, write `--allow-effects=`. If `E0512` reports an added effect, inspect and review it again before changing the allowed set.

Exit codes of `run`: 0 when `main` finishes, 1 when `main` returns `Result.Error`, an unhandled `or die` ends the run, or the program stops with a runtime error, 2 when the script does not pass the checks, exceeds the allowed effects, hits a compiler limit, or the command line is wrong, 3 for an internal error of `benitoite`. `Process.exit(n)` ends with `n`. `run` and executing `test` end with 130 when interrupted (`SIGINT` or `SIGTERM`). Output failures exit with 1.

## Workflow for tests

`benitoite check` reports an error for a file without `main`, so do not use `check` on test files.

1. Write test functions (see [Tests](#tests)).
2. Run `benitoite test --check file.bnt` (or a directory). Fix diagnostics and repeat until the check succeeds with exit status 0; fix warnings too. This checks the same selected tests without running them and requires no `main`. Diagnostics go to standard error, with no output on standard output.
3. Immediately before confirmation, run `benitoite test --check --report=json file.bnt` once. Apply the same report acceptance rules as for scripts, with `kind: "testCheckReport"`. If it fails, return to ordinary `test --check` while fixing the files, then obtain a fresh report before confirmation. Do the confirmation in [Before running](#before-running), using the union of the test functions' declared effects in `aggregateEffects.expanded`. Keep `Assert.Check` in the accepted set; it is part of the test contract.
4. Run `benitoite test --allow-effects=<accepted names> file.bnt`. With this option, every entry must pass preparation and effect comparison before any test starts; a failure rejects the whole run. Fix it, inspect again, and show any added effects to the user before changing the allowed set. Without the option, a file with check errors is skipped while other files can run.

To include documentation examples, keep `--doc` on both the inspection and execution commands. Require version 2 of `testCheckReport` and `testResults`; review the aggregate of ordinary tests and executable doc examples. Check/error examples add no execution permissions. See [Inspecting before execution](references/inspection.md) for the four modes, public imports, partial results, and summary counts.

`test --check` rejects `--allow-effects`, `--max-call-stack`, `--preflight`, `--http-proxy`, `--work`, `--tmp`, `--secrets`, and every `--wasm-*` option. `test --report=json` without `--check` is a usage error. An inspection writes no `test` or `testSummary` lines. When handling partial results, exit statuses, or executing-test summaries, read [Inspecting before execution](references/inspection.md).

## Before running

The harness must read `intervalAnalysis` on inspection reports and targets separately from `complete`. Its `basis: "localIntervals"` and `coverage: "all"`, `"some"`, or `"none"` describe the range of local interval analysis and do not participate in report acceptance. Keep the acceptance rules below; no warnings does not mean safe, even with `all`. For counts, budget stops, usage, and aggregation, see [Local interval analysis](references/inspection.md#local-interval-analysis).

Unknown values, unsupported forms, and exhausted analysis budgets do not by themselves require a code change or a larger `uses` bound. Keep runtime checks and failure handling. Local warnings describe failure only if execution reaches the reported operation or call and every operand or argument evaluates successfully. W0404 covers direct standard shift-count arguments; effect operations and HTTP record fields are outside its scope. See [the examples and analysis boundaries](references/idioms.md#explaining-local-interval-warnings) before interpreting missing warnings.

Before running a script for the first time, and whenever the declared bounds grow beyond what you last showed the user:

1. Accept an inspection only after checking the complete single JSON object, a known `schemaVersion` and `kind`, `status: "ok"`, `complete: true`, and exit status 0. Read its declared upper bound (`targets[0].main.effects.expanded` for scripts, or each selected test's `effects`, and `aggregateEffects`) and tell the user, in the words of the table below, what kinds of operations the program declares. Compare it with each function's `uses` and the file-level `uses` when explaining the code. Declared but unused effects and additions from the file still count. Unknown or failed results are not an empty set, and the bound does not authorize itself. The existing required fields and acceptance rules are described in the processor's [version-pinned English reference (v0.0.15, checkReport 1 and testCheckReport 1/2)](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/reference/benitoite.md#inspection-reports); the optional scope bounds and interval summary are described in [inspection](references/inspection.md).
2. If the list contains `File.Write`, `Process.Run`, `Http.Connect`, or `Http.Listen`, ask the user to confirm before running. For `Process.Run`, also name the commands the script starts; what those commands do is outside the checks of `benitoite`.
3. Treat `IO.All` as including `File.Write` and `Process.Run`. Write the specific effects in `uses` instead of `IO.All`.

A script that passes `check` performs no built-in operation outside the `uses` of `main`. `--allow-effects` checks that the newly checked declared bound is a subset of the accepted set and uses that same checked program for execution. It accepts canonical atomic names without scope arguments; import aliases, `IO.All`, and `*` are rejected. Each accepted name covers all targets of that kind. Use `effects.bounds` and any supported `contracts` details to explain static target bounds. Do not treat them as runtime permissions. Read [inspection](references/inspection.md) before interpreting them. A change to the destination or contents of a write, or to a command within `Process.Run`, can fit the same set. Inspection hashes do not freeze a later run. Static checking does not guarantee the intended result, termination, or success of external operations. This version of `benitoite` does not restrict operations while running: run scripts inside the agent's sandbox.

`processShellReference` describes expression references to the standard shell function anywhere in the checked program, including unused functions and dependencies. It is not a reachability analysis: `present` does not prove a shell will run, and `absent` does not make external commands safe. Review the actual commands when accepting `Process.Run`.

`Process.run` and `Process.runAttached` reject explicit `Command.environment` names starting with `DYLD_` or `LD_` (ASCII case-insensitive), including `LD_RUN_PATH`, empty values, and same-value overwrites, with `IOErrorKind.InvalidInput` before starting a child. Inherited variables remain unchanged, including for `Process.shell`. Allowing `Process.Run` still permits `env` or a shell to set such variables itself; this input rule does not replace OS isolation. See [Running external commands](references/idioms.md#running-external-commands).

| Effect | Tell the user |
|---|---|
| `Console.Write` | writes to standard output and standard error |
| `Console.Read` | reads standard input |
| `File.Read` | reads files and directories |
| `File.Write` | creates, changes, moves, or deletes files and directories |
| `Process.Run` | starts external commands (name them) |
| `Process.Exit` | ends the run with a chosen exit code; `or die` reports its cause and optional message to standard error and exits with status 1 |
| `Process.Environment` | reads command-line arguments, environment variables, the working directory, and the script directory |
| `Clock.Time` | reads the clock and waits for time to pass |
| `Random.Generate` | generates random numbers |
| `Http.Listen` | accepts network connections as an HTTP server |
| `Http.Connect` | connects to HTTP servers over the network |
| `Log` | structured log events; independent of Console.Write and IO.All |
| `State` | uses mutable cells and concurrent tasks inside the program (no outside effect) |
| `Assert.Check` | checks expectations in tests (no outside effect) |
| `IO.All` | all of `Console`, `File`, `Process`, `Clock`, `Random`, and `State` above |

## Language rules that differ from other languages

- There are 36 keywords; see [Keywords as names](references/common-mistakes.md#keywords-as-names). `block` is reserved, including argument labels, fields, import aliases, and names after a dot (E0216). `record` is also accepted where a lowercase name is required, including parameters, argument labels, bindings, and value references; it still starts a record declaration at declaration position. `die` is reserved and cannot be a name, including a label, field, import alias, or name after a dot. It is accepted only in `try value or die` and `try value or die(message)`, with a pure String message, a Show constraint for Result errors, and the Process.Exit effect. A standalone `die` is rejected. `fn`, `pub`, `impl`, `mut`, `async`, `await`, `spawn`, and `select` remain ordinary names, not abbreviations for syntax. Write declarations with `function`, `public`, and `implement`, and anonymous functions with `lambda`. `as`, file-header words, and attribute names have special meanings only in their own contexts. `extensible` is an ordinary name. The argument-free `@extensible` attribute applies to data and record declarations. Outside their defining package, patterns must cover future shapes with an unguarded variable or `_`.
- Except for a short lambda, blocks end with `end` and the keyword: `end function`, `end if`, `end match`, `end lambda`, `end data`, `end record`, `end handle`, `end with`, `end block`. There are no braces and no indentation rules.
- Bind a local name with `bind x <- e`, not `let`. `shadow x <- e` can hide a local name that is already visible, but is discouraged. Prefer a new name describing the new value, even when the hiding is intentional. Names cannot be reassigned.
- A function is `function name(a: Type, b: Type) -> ReturnType uses Effect1, Effect2` ... `end function`. The return type follows `->`, never `:`. Return values with `return`. Start the value on the same physical line as `return`; an immediate line break ends the statement even inside parentheses and is an error (E0201). After the value has started, ordinary multiline continuation is allowed (operators, parentheses, call arguments, and `then`). Short lambdas must still fit on one physical line.
- Prefer `match` for selecting a value or action. Use `if` without `else` for a conditional action or an early return. `else` and `else if` are valid but are discouraged; this advice adds no warning. Preserve condition evaluation count and order, evaluate only the selected branch, and keep `return` in the same function or lambda. For effectful conditions, nest matches on booleans instead of moving the conditions into guards.
- For a final catch-all branch, prefer a fresh name such as `case other ->` or `case otherCode ->`. It is an ordinary binding, not a keyword; avoid collisions with outer local names and put no unreachable branch after it. `case _ ->` is valid. This advice does not apply to `_` inside constructors, discarded bindings, or partial applications.
- Prefer a short lambda for one statement: `List.map(xs: xs, f: lambda(value) return value * 2)`. Its whole header and body must fit on one physical line; a non-`Unit` result still needs `return`. A body starting on the header's last line takes `end lambda` only immediately after its statement on that same physical line. A terminator on a later line closes the corresponding outer lambda; blank or comment lines do not change that correspondence. For a multiline body, start on the line after the header and add `end lambda`. Before adding a second statement, switch to the multiline form. The formatter preserves the chosen ending.
- Parenthesize the inner lambda in a directly nested pair if either omits its terminator: `lambda(x) return (lambda(y) return x + y)`. Call arguments and binding statements provide independent boundaries. A pipe in `lambda(x) return x + 1 |> increment` belongs to the body; `(lambda(x) return x + 1)(3)` calls the lambda itself.
- Match patterns with `match value with`, then one `case pattern -> body` per line, then `end match`. A handler is `handle body with` / `case Module.operation(arguments) -> clause` / `end handle`.
- Declare data types with `data Name` ... `end data` and records with `record Name` ... `end record`.
- `@extensible` marks `IOErrorKind`, `NetworkErrorKind`, `Json.ParseError`, `Json.Codec.ConversionError`, and `Csv.ParseError`; it is also available on user data and records. Outside their defining package, cover future shapes with an unguarded variable or `_`, even after every known constructor (including `Other`). A record pattern's `..` only omits current fields: use getters or a `match` with a branch for future shapes instead of a destructuring `bind`. Construction, updates, and getters keep their contracts; record field additions have no compatibility guarantee. `Result` and `Option` remain closed. See [Records and data types](references/idioms.md#records-and-data-types).
- Constructors are written with their type name, in expressions and in patterns: `Option.Some(x)`, `Option.None`, `Result.Ok(x)`, `Result.Error(e)`, `Shape.Circle(r)`.
- Operators: `=` and `<>` compare; `and`, `or`, `not` are logical; `div` and `mod` divide integers; `+` also joins strings. `==`, `!=`, `&&`, `||`, `!` do not exist.
- Use `try e or return` in reusable functions, libraries, and callbacks. It returns the failure from the innermost function or lambda, whose return type must be a matching Result or Option. Convert different error types with `Result.mapError` first. Bare `try e` is permanently fixed to the same returning meaning and adds no Show requirement. The input includes pipes up to the action: `try File.readText(p) |> Result.mapError(r: _, f: lambda(error) return IOError.message(error)) or return`.
- Prefer `try e or die` or `try e or die(message)` in an entry point that should end on failure. It allows any enclosing return type and adds Process.Exit; import `Benitoite.Unofficial.IO.Process` for `uses Process.Exit`. Result errors require Trait.Show; Option does not. The standard Show for IOError, NetworkError, Json.ParseError, and Csv.ParseError returns their message unchanged. Success evaluates neither the pure String message nor Show; failure evaluates message, then Show, then exit. No Console.Write is needed for the host report. See [Program shape and error handling](references/idioms.md#program-shape-and-error-handling) for boundaries, handlers, and stopping rules. A main that returns Result.Error or cannot use Process.Exit can use `or return`.
- For an ordinary call with two or more parameters, label every argument: `List.map(xs: xs, f: action)`. Do not mix named and positional arguments. A one-parameter function accepts `f(value)` or `f(name: value)`; use `f()` for zero parameters. Labels can be written in any order, but evaluation is the callee first, then argument expressions once each in source order. Labels refer to parameters, not local values. These rules also apply to built-ins, function values, methods, effect operations, and external functions. Direct data constructors and patterns, attributes, handler bindings, and `resume` keep their own syntax.
- Function types include names: `function(value: T) -> U`. Names and their order must match every callback contract, even for a single parameter. `List.map` takes `value`, `List.fold` takes `acc, value`, `Map.map` takes `key, value`, and `Result.mapError` takes `error`. Keep expected names even for unused parameters; use a local `bind` for a descriptive alias. Wrap a function with another contract: `lambda(value) return Integer.toString(value)`. Do not invent a contract from call-label order; add a named function-type annotation when E0455 says the contract is unknown.
- Without direct holes, `xs |> List.map(f: action)` supplies the first declared parameter. Label the remaining arguments and do not supply the first parameter twice. Evaluation is the left side once, then the right callee, then explicit arguments in source order. With direct holes, or a parenthesized right side, the pipe calls the resulting function with one argument; two holes do not trigger automatic partial application.
- `_` makes a partial application only as a direct argument of a call: `Result.mapError(r: _, f: lambda(error) return IOError.message(error))`. Holes inherit target parameter names in source order: `f(b: _, a: _)` takes `b, a`. The callee and fixed expressions run when that generated function is called. Positional constructor values and direct constructor holes use original position names `arg1`, `arg2`, etc.; record constructor values use field names, and record accessors take `value`. See `references/idioms.md` for examples of adapting contracts.
- `return` is used in function and lambda bodies. The value of an `if`, a `match` arm, or a handler clause is its last expression; a `return` inside a `case` body returns from the whole function. A function or lambda that produces a value must end with `return`, also when its last expression is a `match` or an `if`: `lambda(acc, value) return acc + value`. A `lazy` body and a `match` guard cannot contain `return` or `try`, except inside a lambda written there (not inside a call with `_`).
- The value of type `Unit` is written `()`: `Result.Ok(())`.
- Records are built with named arguments and read with the type name: `bind item <- Item(name: "pen", price: 120)`, `Item.price(item)`, and copied with changes as `Item(..item, price: 100)`. `item.price`, `Item { ... }`, and `Item(price = 100)` are errors.
- Calls take no type arguments: write `Map.empty()`, not `Map.empty[String, Integer]()`. Add an entry to a map with `Map.set(m: m, k: key, value: value)`; there is no `Map.insert`. Parsing functions such as `Integer.parse` return `Option`.
- Type arguments use brackets: `List[Integer]`, `Map[String, Integer]`, `Result[Unit, String]`. `List<Integer>` is not valid.
- `with r = acquire() do ... end with` releases its resources in reverse order when the block ends. `TaskGroup.spawn(group: group, action: lambda() ... end lambda)` starts a task in a group opened with `TaskGroup.open()`, and `Task.await(task)` waits for its result; releasing the group waits for all its tasks.
- User-defined operations can constrain value type parameters, for example `function render[T: Trait.Show](value: T) -> String`. The caller selects the implementation, and the clause can use those methods for any caller type. Constraints add no public arguments. Function values, `_` holes, and `|>` use the same public parameter names and evaluation order as direct calls. Clause lambdas can capture the constraints; nested clauses keep their own constraints. Operations cannot declare type constructor parameters, effect variables, or their own `uses`.
- A handler that handles only some operations of an effect does not remove the effect from the type. Functions whose type has `State` (`Reference`, `TaskGroup`, `Task.await`, `close...`) cannot be handled.
- Maps and sets are ordered by key, not by insertion.
- Numeric widths are distinct types with no implicit conversion. Unsuffixed `1` is always `Integer`; use `1s32` for `Integer32` and `1.0f32` for `Float32`. Suffixes (`s8`–`s64`, `u8`–`u64`, `f32`/`f64`) are provisional and may change as the syntax is revised. `Integer64` = `Integer`, `Float64` = `Float`, `UnsignedInteger8` = `Byte`, and `UnsignedInteger` = `UnsignedInteger64`. Keep `Integer`, `Float`, and `Byte` as the usual names. `Byte` has no arithmetic, and unsigned types have no unary minus.
- Integer arithmetic stops on overflow (including unsigned subtraction below zero) or division by zero. Failed numeric conversions return `Option.None`; check the per-module signatures. `Float32` rounds after each operation. See the numeric conversion examples in `references/idioms.md`.
- Experimental `@external("wasm", "path.wasm", "export")` functions use a binary import-free Component Model component and have no body or `end function`. Concrete records/data, flags as `Set` of argument-free constructors, and `Map` with WIT-compatible keys can cross the boundary. External resource types require `uses State`; other external calls are pure. The generated adapter counts packed bytes and separately limits logical value construction with the same `--wasm-transfer` value. See the WIT examples and limits in `references/idioms.md`.
- Strings interpolate with `"${expression}"`. Comments start with `//`.
- There is no `null`, no exception, and no loop statement. Use `Option`, `Result` with `try`, and `List.map`, `List.fold`, `List.forEach`, or recursion.
- Import every module outside the prelude, also when it only appears in `uses`. Unofficial modules (all IO and network modules, `Json`, `Csv`, and others) are imported under `Benitoite.Unofficial`: `import Benitoite.Unofficial.IO.Console`, then referred to as `Console`. `import Benitoite.IO.Console` is an error. The unofficial modules are `IO.Console`, `IO.File`, `IO.Process`, `IO.Clock`, `IO.Random`, `Network.Http`, `Json`, `Json.Codec`, `Failure`, `Test.Property`, `Csv`, `Regex`, `Scope`, `Range`, `NonEmptyList`, `Log`, `SourceLocation`, `Path`, `Time`, `Encoding`, and `Hash`; for example `import Benitoite.Unofficial.Network.Http` is referred to as `Http`. Do not rename the modules that declare effects (the IO and network modules, `IO`, `Log`, and `Assert`) with `as`; that is an error, so that `uses` always shows the real effect names.
- Every function that performs an effect, directly or through a call, lists it after `uses`. Network effects (`Http.Connect`, `Http.Listen`) are not part of `IO.All`.
- A single file-level `uses`, after imports and before declarations, adds its effects to every top-level function, including `main` and `@test`. The effective contract is the union with each function's own `uses`; unused additions still need accepted effects. Function types, lambdas, trait and implement methods do not receive these additions. Put pure callbacks and Property helpers in a file without the shared declaration. A handler inside `main` cannot cancel the file's added contract: remove the shared declaration or move the entry to another file when its added effects are forbidden. Documentation examples are independent modules and do not inherit the outer file's declaration. See the checked [file-level examples](references/idioms.md#file-level-effects-and-pure-helpers).
- A statement whose value is not `Unit` is an error: handle each `Result` with `try`, `match`, or `bind _ <-`.
- `Process.shell` runs its string with `/bin/sh -c`. Write only POSIX sh: no bash arrays, no `[[ ]]`, no `{a,b}` expansion, no `$'...'`. Prefer `Process.run` with an argument list when no shell feature is needed.

A complete script:

```files
name: input.txt
one
two
three
```

```benitoite
import Benitoite.Unofficial.IO.Console
import Benitoite.Unofficial.IO.File

function main() -> Result[Unit, String] uses File.Read, Console.Write
  bind lines <- try File.readLines("input.txt") |> Result.mapError(r: _, f: lambda(error) return IOError.message(error)) or return
  List.forEach(xs: lines, f: lambda(value) Console.writeLine("${String.characterCount(value)} ${value}"))
  return match List.head(lines) with
    case Option.Some(first) -> Result.Ok(Console.writeLine("first: ${first}"))
    case Option.None -> Result.Error("input.txt is empty")
  end match
end function
```

```output
3 one
3 two
5 three
first: one
```

## Checked values and local builders

Use public construction and inspection functions for opaque types; constructors, updates, patterns and automatic accessors are private to the owner module (E0340). Direct Regex/Scope calls reject known invalid inputs even in tests; this includes `Scope.checkPathIn` and known host/port conditions of `Http.checkRequestIn`, whose URL parsing remains at runtime. Pass invalid inputs through an ordinary function parameter to test runtime Error. Range retains runtime Result.Error for constants too. Scope proves spelling membership, not permission, DNS/filesystem identity or IO success. See `references/common-mistakes.md` and `references/stdlib/Scope.md` / `references/stdlib/Range.md`.

For closed scope syntax, invariant indices, required admission reasons, and checks with fixed path bases, use the processor's [scoped effects](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/reference/benitoite.md#scoped-effects) and [scoped values and IO](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/reference/benitoite.md#scoped-values-and-io) contracts. The embedded grammar, diagnostics, and standard-library references describe the installed version's syntax, diagnostics, and signatures.

`File.readTextIn`, `readBytesIn`, `writeTextIn`, `appendTextIn`, `writeBytesIn`, and `appendBytesIn` take a checked `Scope.PathIn`. Their `File.Read` or `File.Write` effect uses the same range as that input type. They operate on the path retained by the check; the range describes path strings and does not isolate symbolic-link targets or special files.

`Http.sendIn` takes a checked `Http.RequestIn` and has `Http.Connect` at that input's endpoint range. It sends the retained request without following redirects and does not use proxy environment variables; when `run` or executing `test` is given `--http-proxy`, every client connection goes through that explicit HTTP proxy, including plain `http` with `CONNECT host:80`. A user name and password written in the proxy URL may be visible to other users of the same machine in the process list (`ps` and similar tools). 3xx responses are returned. An explicit Host header must have the same effective host and port as the URI and retained endpoint; a mismatch returns `NetworkErrorKind.InvalidInput`. `Http.send` keeps its automatic redirect behavior and Top effect. A complete `Http.Connect` handler needs both `send` and `sendIn`; a handler for `send` alone leaves `Http.Connect`. Endpoint ranges cover host/IP strings and ports before DNS and OS conversion, and do not constrain schemes, fixed origins, message contents, or runtime permission. During TLS certificate validation, the OS may fetch intermediate certificates or revocation information from other destinations; the endpoint range does not guarantee the destinations of this additional traffic. See the checked examples in `references/idioms.md`.

Write a projection or widening call directly on the right-hand side of `bind` before using its result in another expression. A narrow function or handler argument, or a value obtained through a declared narrow return type, has no local check provenance, so this form still cannot project or widen that value. To keep the narrow contract, forward it unchanged to a scoped entry such as `File.readTextIn` or `Http.sendIn`. For a function parameter, widen the bound checked value in the caller where check provenance is available, and give the parameter that wider type. For a handler clause parameter, change the argument type in the operation declaration. A Top clause parameter also requires a Top protected body, and the enclosing `uses` contract may need to be widened. A bare `Scope.PathIn` or `Http.RequestIn` parameter accepts all targets, and IO through it has a Top range. These are current precision limits of projection and widening.

A complete handler needs all 13 File.Read operations, all 16 File.Write operations, or both Http.Connect operations. Partial handlers retain the effect, and clause IO remains outside the handled body. The processor lists the operation sets and missing-clause examples under [complete and partial handlers](https://github.com/tecogonaz0439/Benitoite/blob/v0.0.15/docs/reference/benitoite.md#complete-and-partial-handlers).

Import `Benitoite.StringBuilder`, `Benitoite.ListBuilder`, or `Benitoite.BytesBuilder` explicitly. Builders are second-class values: declare a matching annotated local bind with a direct new() call, and use only direct dedicated operations. Declarations and dedicated operations add no State; ordinary argument effects remain. Builders cannot be passed to ordinary functions, returned, stored, compared, interpolated, or captured by lambda/lazy/partial application/handler clauses. Bind a copy or length before creating a callback; build fragment lists before appendAll. Copies allocate immutable snapshots; referenced element cells remain shared. Repeated intermediate copies have proportional cost. There is no clear/reserve/finish operation; ordinary Reference/task/resource effects remain. See the corresponding generated builder module reference for signatures.

Use `block ... end block` to keep builder declarations and work inside one expression; its last expression is its value, and a final bind/empty block is Unit. It introduces local scope but no return boundary. Do not return the builder itself. Integer ranges covering the complete signed 64-bit domain are exhaustive: omit a following catch-all (E0602), while guarded ranges and gaps still need coverage.

Log and SourceLocation are prelude modules. Call `SourceLocation.here()` directly where the desired position is written; wrappers should take an explicit Location. Function values/holes/pipes are E0467. `Log.info(message: ..., attributes: [Log.attribute(key: ..., value: ...)], location: SourceLocation.here())` needs uses Log and, when declared, accepted effect Log. IO.All and Console.Write do not include Log. Arguments are eager even if disabled; guard expensive formatting with Log.enabled(Log.Level.Debug). Default stderr output accepts Info and above. Log.error does not terminate. Handle emit and enabled together; withTextLogger requires Console.Write, withSinks preserves sink effects, and withAttributes forwards Log. Log cannot be renamed with as. Checked list APIs are in Range and NonEmptyList; get takes only the checked index, which retains its original list. See references/idioms.md.

For an already-open file sink, capture the Writer inside its `with` block and pass `Log.formatRecord(record: record)` to `File.writeLine`. For JSON lines, convert the record in application code. See [File and JSON log sinks](references/idioms.md#file-and-json-log-sinks) for executable examples, duplicate attributes, numeric values, and flush/close failures. Ask the harness to review the remaining sink effects before running.

## Choosing collection and sequencing functions

When the container is known, use `List.map/fold`, `Option.map/andThen`, or `Result.map/andThen/mapError`. Use the smallest class constraint needed only when one function must work with several containers: `Trait.Functor`, `Trait.Applicative`, or `Trait.Monad` for one type parameter; `Trait.Functor2`, `Trait.Applicative2`, or `Trait.Monad2` for two. Import `Benitoite.Trait` explicitly. The two-parameter classes transform `F[A, X]` while keeping `X`; their standard implementation is `Result`. They do not make `Result` usable with the one-parameter `Monad` or `Traversable`.

Use `andThen/flatMap` to continue with a successful value, keeping the same error type (use `Result.mapError` to align different error types). Use `try … or return` to return a failure to the caller, `or die` to report it and end the run, and `Failure.toResult` to turn a typed `Failure.Fail[E]` into a `Result` and remove the handled Fail from the enclosing effect bound. These serve different purposes. For E0506 on the standard Fail, import `Benitoite.Unofficial.Failure`, call `Failure.toResult` inside `main` or the `@test` function, and remove the handled Fail from that entry's `uses` while keeping other effects. A user-defined effect named Fail or Log still needs its own handler. For display, comparison, and combination, choose concrete functions or `Show`/`Order`/other classes by their meaning: do not mechanically replace numeric `toString` with `Show`, or built-in Float comparisons with `Order[Float]`. See [Concrete and generic containers](references/idioms.md#concrete-and-generic-containers) for checked examples.

## Tests

A test is a function with `@test("description")`, no parameters, and the return type `Unit` or `Result[Unit, String]` (use the latter when the test uses `try e or return`). Check with `Assert.equal(actual: actual, expected: expected)`. Replace an operation such as `File.readText` or `Process.run` with a handler so that the test does not touch the outside world; more examples are in `references/idioms.md`. Checks in generic helpers recover constructor names when the caller's types can be determined; otherwise, a type may remain unknown. If a report shows `<constructor #n of an unknown type>` (the zero-based constructor position), compare values with a concrete type in the check to show their names.

A complete `File.Read` handler needs all 13 operations, including both new read operations; a complete `File.Write` handler needs all 16 operations, including the four new write operations.

```benitoite test
import Benitoite.Unofficial.IO.File

function firstLine(path: String) -> Result[String, String] uses File.Read
  bind text <- try File.readText(path) |> Result.mapError(r: _, f: lambda(error) return IOError.message(error)) or return
  return Option.okOr(o: List.head(String.lines(text)), error: "empty file")
end function

@test("firstLine returns the first line")
function firstLineWorks() -> Unit uses Assert.Check, File.Read
  bind result <- handle
    firstLine("data.txt")
  with
    case File.readText(_) -> resume(Result.Ok("alpha\nbeta\n"))
  end handle
  Assert.equal(actual: result, expected: Result.Ok("alpha"))
end function
```

## Reference documents

Read these when you need them:

| Document | When to read it |
|---|---|
| `references/idioms.md` | Writing a common task: files, JSON, CSV, external commands, arguments, HTTP, collections, records, tests, numeric conversions, and WASM/WIT declarations. |
| `references/inspection.md` | Integrating a harness or interpreting inspection reports, build information, effect limits, test summaries, and embedded Skill queries. |
| `references/common-mistakes.md` | A diagnostic comes from a habit of another language (`let`, braces, `==`, missing imports). |
| `references/language-comparison.md` | You know how to write something in Python, JavaScript, or Rust and need the Benitoite form. |
| `references/diagnostics.md` | A diagnostic code (`E0201`, `W0501`, ...) is unclear. |
| `references/grammar.md` | You need the exact syntax of a construct. |
| `references/stdlib/index.md` | You need a standard library module: it lists every module with its import name. |

Each module has its own file named `references/stdlib/<Module>.md`, such as `references/stdlib/List.md` or `references/stdlib/IO.Console.md`; follow the links from `references/stdlib/index.md`.

For pure JSON conversions, import `Benitoite.Unofficial.Json.Codec`. Its basic and
container functions return `Result[..., Codec.ConversionError]`; Integer/Float
kinds are strict and non-finite Float is rejected. List/Map stop at the first
index/key failure. ConversionError has an outer-to-inner Field/Index/Key path;
its Show reports the path and kinds without automatically printing input values.
The codec requires no Fail; choose `Failure.fromResult` explicitly at an application boundary.

For pure property trials, import `Benitoite.Unofficial.Test.Property` and call
`Property.check(config: ..., gen: ..., shrinker: ..., property: ...)` from one
ordinary `@test`. The property returns `Result[Unit, String]` and all
callbacks are pure; runtime stops and interruptions propagate normally. Match
an Error and return `Property.formatFailure(failure: ..., show: ...)` as the
test's String error; show has type `function(value: T) -> String`. `test --check` executes no
callbacks. Config uses an explicit seed and inclusive budgets: trials 1..10000,
size 0..10000, maxShrinks 0..100000, maxShrinkWork 0..1000000. Supply
all five Config fields; start with maxShrinkWork: 10000 for small examples
(the recommendation remains subject to performance measurement). Invalid settings
call no callbacks. Shrinker.candidates returns ShrinkStep (Done/Yield/Skip),
not List; write deferred continuations rather than collecting a whole list.
The initial candidates call and each continuation cost one work unit; each
candidate property call costs one work unit and one shrink. Either zero budget
skips the shrinker, and both counters accumulate after failing candidates restart.
An exhausted budget never calls a continuation just to discover Done. These
budgets do not bound time or allocation within a callback.
Integer generators include both endpoints, Float generators are finite, and
nested container sizes are not total resource bounds. Shrinking counts all
candidate trials, even cycles; the reduced input is not promised minimal.
Keep the config, libraryVersion (2.0.0), GENERATOR_VERSION for generated code,
handwritten sources, original/reduced input and messages for replay. The same
seed alone does not reproduce counterexamples across library versions.
See `references/stdlib/Test.Property.md` for Gen/Shrinker fields and each API.
The source repository includes a development derive tool for record codecs,
Gen/Shrinker functions, and explicitly requested Show/Order implementations
(see `tools/derive/README.md`). Show/Order target flags are independent booleans;
Property and Show/Order support value type parameters and regular recursive
records within one module; JSON retains its monomorphic, noncyclic scope. Pass
Gen/Shrinker arguments only for used type parameters, in declaration order.
Generated Show/Order implementations carry the required parameter constraints;
every field needs the corresponding dictionary. Recursive shrinkers defer their
work, deleting recursive containers before shrinking one field at a time.
Show uses field order and each field's quoting;
Order stops at the first non-Equal field. Neither supplies builtin equality,
key constraints, or a serialization format. Existing handwritten implementations
are protected. An opaque record may explicitly request Show/Order in its owner
module; review the proposed opaque display before applying it. JSON/Property
generation refuses a target module with file-level `uses`; Show/Order-only
targets remain accepted. Replace the file declaration with individual `uses` on
the functions that need effects, or move the type definition and derive target
to a pure model module and import it from effectful code. Changing only the
configured `source` cannot move generated output away from its declaring type.
For existing regions, follow the target removal/relocation procedure in
`tools/derive/README.md` before making a fresh preview.
The derive tool's declaration inventory and semantic hashes use version 5,
including type/effect indices and standard signature ranges. Manifest, receipt,
and generation-record envelopes remain version 3. Manifests and generation records
carry `inventoryVersion: 5` and `hashVersion: 5`; receipts stay tied to the exact
manifest and record hashes. Generator rules are `3.2.0-refinement` with Property
template revision 4, and settings stay 1.
Old manifests and receipts do not authorize a new apply; approval is tied to the
exact reviewed manifest hash and input/tool identities. An unchanged generator
version does not make old semantic hashes comparable or preserve approval.
The same seed alone does not reproduce
an old generation distribution. Use handwritten checked construction for
opaque types (including custom codecs/generators for opaque fields). In an environment with
only the distributed executable and Skill, write these functions directly using
Codec and Property APIs.
