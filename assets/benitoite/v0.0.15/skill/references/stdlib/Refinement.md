# Benitoite.Refinement

Status: unofficial. Import it with `import Benitoite.Unofficial.Refinement`. When the module becomes standard, the import name changes to `import Benitoite.Refinement`.

Refer to its declarations as `Refinement.<name>`, for example `Refinement.CheckError`.

Explicit runtime checks of refinement types. Unofficial.

```benitoite
public record CheckError
  expected: String
end record
```

The expected type, shown in the same format as diagnostics. Do not parse this text.

```benitoite
public function check[T, U](value: T) -> Result[U, CheckError]
```

Checks value against the refinement of the expected result type. Annotate the result when the refinement is not unique.
