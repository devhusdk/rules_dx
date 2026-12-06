resource sa 'Microsoft.Storage/storageAccounts@2023-01-01' = {
  name: 'dxtrivystorage'
  location: 'westeurope'
  kind: 'StorageV2'
  sku: {
    name: 'Standard_LRS'
  }
  properties: {
    supportsHttpsTrafficOnly: false
  }
}
