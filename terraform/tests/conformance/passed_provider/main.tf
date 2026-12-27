terraform {
  required_version = ">= 1.5"
  required_providers {
    null = {
      source                = "hashicorp/null"
      version               = "3.2.4"
      configuration_aliases = [null.passed]
    }
  }
}

resource "null_resource" "jobs" {
  provider = null.passed
}
