Update the dependency records in the project's package.bnt by running `benitoite package update`.
Use this after raising the `language` version in the root and dependency package.bnt files with edit; run benitoite_check afterward. Do not raise the version with this tool: it never changes `language`.
Pass `alias` only to update that dependency, or omit it to update the dependencies that already have a recorded hash. `package add` and `package move` are unavailable.
The tool first runs the processor as a preview, then asks the user before writing package.bnt. The user confirms every write, so nothing is remembered. When nothing would change, it returns the processor's output without asking.
It writes only the project's package.bnt. If dependencies are declared in main.bnt, it refuses; move `language` and `dependency` into package.bnt with edit, then call it again.
This tool cannot be used in a non-interactive run; it refuses before starting the processor.
The preview reads the same files as benitoite_check, including dependencies outside the project. The confirmation does not show a dependency's `path`.
