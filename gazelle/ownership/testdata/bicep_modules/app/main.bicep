// module gone '../gone/gone.bicep' = {}
targetScope = 'subscription'
extension 'br:mcr.microsoft.com/bicep/extensions/microsoftgraph/v1.0:0.1.8-preview'
import {location} from '../types/shared.bicep'
import * as utl from 'br/public:avm/utl/types:1.0.0'

module vnet '../net/vnet.bicep' = [for i in range(0, 2): {
  name: 'vnet-${location}-${i}'
  params: { config: loadJsonContent('config.json', '$.a') }
}]

module ama 'br:MCR.microsoft.com/bicep/avm/ptn/alz/ama:0.1.0' = {
  name: 'ama'
}

var setup = sys.loadTextContent('scripts/setup.sh')
var outside = loadTextContent('../net/vnet.txt')
