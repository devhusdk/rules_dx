terraform {
  required_version = ">= 1.5"
}

module "child" {
  source = "./modules/child"
  name   = var.name
}
