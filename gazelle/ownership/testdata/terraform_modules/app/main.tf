terraform {
  required_version = ">= 1.9"

  required_providers {
    aws = "~> 1.0"
    mine = {
      source  = "Example/Custom"
      version = "~> 1.0"
    }
    unlocked = {
      source  = "example/unlocked"
      version = "~> 1.0"
    }
  }
}

module "network" {
  source = "../modules/network"
}

module "registry" {
  source  = "terraform-aws-modules/vpc/aws"
  version = "5.0.0"
}

module "outside" {
  source = "../../elsewhere"
}

resource "terraform_data" "built_in" {}
