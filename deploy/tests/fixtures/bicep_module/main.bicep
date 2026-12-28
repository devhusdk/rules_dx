import { greeting } from 'greeting.bicep'

@description('Name to greet.')
param name string

@description('The greeting.')
output message string = greeting(name)
