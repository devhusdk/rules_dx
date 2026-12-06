@{
    IncludeDefaultRules = $true
    Rules               = @{
        PSAlignAssignmentStatement                  = @{ Enable = $true }
        PSAvoidExclaimOperator                      = @{ Enable = $true }
        PSAvoidSemicolonsAsLineTerminators          = @{ Enable = $true }
        PSAvoidUsingDoubleQuotesForConstantString   = @{ Enable = $true }
        PSAvoidUsingWriteHost                       = @{ Enable = $true }
        PSPlaceCloseBrace                           = @{ Enable = $true }
        PSPlaceOpenBrace                            = @{ Enable = $true }
        PSUseConsistentIndentation                  = @{ Enable = $true }
        PSUseConsistentParameterSetName             = @{ Enable = $true }
        PSUseConsistentParametersKind               = @{ Enable = $true }
        # contradicting pair: PSAlignAssignmentStatement pads hashtable '=' to a column, which PSUseConsistentWhitespace would flag
        PSUseConsistentWhitespace                   = @{
            Enable                                  = $true
            IgnoreAssignmentOperatorInsideHashTable = $true
        }
        PSUseCorrectCasing                          = @{ Enable = $true }
        PSUseSingleValueFromPipelineParameter       = @{ Enable = $true }
    }
}
