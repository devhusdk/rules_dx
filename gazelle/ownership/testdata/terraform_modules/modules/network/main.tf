module "shared" {
  source = "./../shared"
}

# module "comment" { source = "../../app" }

resource "null_resource" "first" {
  provisioner "local-exec" {
    command = "module x { source = ../../app }"
  }
}

data "null_data_source" "second" {
  provider = time.other
}
