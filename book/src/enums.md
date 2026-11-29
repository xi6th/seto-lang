# Enums and match

```seto
class Shape(Enum):
    Circle: f64
    Rect: tuple[f64, f64]
    Empty: None

    def area(self) -> f64:
        match self:
            case Shape.Circle(r):
                return 3.0 * r * r
            case Shape.Rect(w, h):
                return w * h
            case Shape.Empty:
                return 0.0

print(Shape.Rect(2.0, 5.0).area())
```

`match` checks that every case is covered, supports guards (`case Shape.Circle(r) if r > 1.0:`),
literals, or-patterns and nested patterns, and acts as a safe downcast on class hierarchies.
