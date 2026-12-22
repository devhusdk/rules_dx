module sized 'br:mcr.microsoft.com/bicep/dx/sized:1.0.0' = {
  name: 'sized'
  params: {
    size: 1
  }
}

resource sa 'Microsoft.Storage/storageAccounts@2023-01-01' = {
  name: 'dxregistrystorage'
  location: 'westeurope'
  kind: 'StorageV2'
  sku: {
    name: 'Standard_LRS'
  }
  properties: {
    supportsHttpsTrafficOnly: false
  }
}
