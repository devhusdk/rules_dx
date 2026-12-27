namespace cpp dx.thrift
namespace java dx.thrift

struct Shape {
  1: string name
}

service Shapes {
  Shape get(1: string name)
}
