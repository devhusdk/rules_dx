@description('Name of the thing.')
param name string

@description('Echo of the name.')
output greeting string = name
