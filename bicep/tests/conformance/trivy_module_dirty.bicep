resource known 'Microsoft.Storage/storageAccounts@2023-01-01' existing = {
  name: 'dxknownstorage'
}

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

module echo 'clean.bicep' = {
  params: {
    name: known.id
  }
}
