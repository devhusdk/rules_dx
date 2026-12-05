output "name" {
  description = "Upper-cased name from the child module."
  value       = module.child.name
}
