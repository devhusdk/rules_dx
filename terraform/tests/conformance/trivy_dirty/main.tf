terraform {
  required_version = ">= 1.5"
}

resource "aws_cloudwatch_log_group" "logs" {
  name = "app"
}
