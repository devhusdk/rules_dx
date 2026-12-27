resource "terraform_data" "checked" {}

action "aws_lambda_invoke" "warm" {
  config {
    function_name = "warm"
    payload       = "{}"
  }
}

check "clock" {
  data "time_static" "now" {}
}
