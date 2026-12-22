@description('Size to request.')
param size int

module sized 'br:mcr.microsoft.com/bicep/dx/sized:1.0.0' = {
  params: {
    size: size
  }
}

@description('Size the registry module reports.')
output size int = sized.outputs.size
