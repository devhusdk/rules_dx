provider "time" {}

module "shared" {
  source = "../modules/shared"
}

module "hidden" {
  source = "../.modules/net"
}
