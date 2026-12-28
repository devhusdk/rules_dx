mock_provider "aws" {
  source = "./tests/mocks"
}

run "plans" {
  command = plan
}
