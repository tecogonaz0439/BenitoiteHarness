# Benitoite.NonEmptyList

Status: unofficial. Import it with `import Benitoite.Unofficial.NonEmptyList`. When the module becomes standard, the import name changes to `import Benitoite.NonEmptyList`.

Refer to its declarations as `NonEmptyList.<name>`, for example `NonEmptyList.NonEmptyList`.

A nonempty list, expressed as a refinement of List. Head returns an element and tail may be empty.
The list retains its elements and shares any Reference values they contain. Import this module explicitly.
Equality, key ordering, and Trait.Show are those of List: equality compares elements structurally and keys compare lexicographically. Map.keys and Set.toList return ascending key order.

```benitoite test
import Benitoite.Unofficial.NonEmptyList
import Benitoite.Trait
@test
function nonEmptyExample() -> Unit uses Assert.Check
  match NonEmptyList.fromList([3, 4]) with
    case Result.Ok(checked) ->
      Assert.equal(actual: NonEmptyList.head(checked), expected: 3)
      Assert.equal(actual: NonEmptyList.tail(checked), expected: [4])
      Assert.equal(actual: Trait.Show.show(checked), expected: "[3, 4]")
      bind mapped <- NonEmptyList.map(value: checked, f: lambda(value) return Integer.toString(value) end lambda)
      Assert.equal(actual: NonEmptyList.toList(mapped), expected: ["3", "4"])
    case Result.Error(_) -> Assert.fail("nonempty input was rejected")
  end match
end function
```

```benitoite
public type NonEmptyList[T] = List[T]{xs | 0 < List.length(xs)}
```

A List whose length is positive. Any List with a proven positive length can be used directly.

```benitoite
public data EmptyListError
  EmptyList
end data
```

Construction failed because the input list was empty. The input list is not retained.

```benitoite
public function fromList[T](values: List[T]) -> Result[NonEmptyList[T], EmptyListError]
```

Checks whether the list is nonempty. Even a constant empty input returns Result.Error.

```benitoite
public function toList[T](value: NonEmptyList[T]) -> List[T]{r | 0 < List.length(r) and List.length(r) = List.length(value)}
```

Returns all elements in the original order, preserving shared Reference elements.

```benitoite
public function head[T](value: NonEmptyList[T]) -> T
```

Returns the first element without an Option wrapper.

```benitoite
public function tail[T](value: NonEmptyList[T]) -> List[T]{r | List.length(r) = List.length(value) - 1}
```

Returns the remaining elements, which may be empty.

```benitoite
public function map[T, U, effect E](value: NonEmptyList[T], f: function(value: T) -> U uses E) -> List[U]{r | 0 < List.length(r) and List.length(r) = List.length(value)} uses E
```

Applies f once to each element, from first to last. Effects and failures propagate; a successful result remains nonempty.
