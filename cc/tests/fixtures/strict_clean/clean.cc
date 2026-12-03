namespace {

class Shape {
public:
  Shape() = default;
  Shape(const Shape &) = delete;
  auto operator=(const Shape &) -> Shape & = delete;
  Shape(Shape &&) = delete;
  auto operator=(Shape &&) -> Shape & = delete;
  virtual ~Shape() = default;
  [[nodiscard]] virtual auto Sides() const -> unsigned = 0;
};

class Square final : public Shape {
public:
  Square() = default;
  Square(const Square &) = delete;
  auto operator=(const Square &) -> Square & = delete;
  Square(Square &&) = delete;
  auto operator=(Square &&) -> Square & = delete;
  ~Square() override = default;
  [[nodiscard]] auto Sides() const -> unsigned override { return 4U; }
};

auto Wrap(unsigned value) -> unsigned { return value % 4U; }

} // namespace

auto main() -> int {
  const Square square;
  const Shape &shape = square;
  return static_cast<int>(Wrap(shape.Sides()));
}
