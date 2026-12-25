using DxPackageTest: check_package

const package = Base.require(Main, Symbol(only(ARGS)))

check_package(package)
