@{
    IncludeRules        = @(
        'PSAlignAssignmentStatement'
        'PSAvoidAssignmentToAutomaticVariable'
        'PSAvoidDefaultValueForMandatoryParameter'
        'PSAvoidDefaultValueSwitchParameter'
        'PSAvoidExclaimOperator'
        'PSAvoidGlobalAliases'
        'PSAvoidGlobalFunctions'
        'PSAvoidGlobalVars'
        'PSAvoidInvokingEmptyMembers'
        'PSAvoidMultipleTypeAttributes'
        'PSAvoidNullOrEmptyHelpMessageAttribute'
        'PSAvoidOverwritingBuiltInCmdlets'
        'PSAvoidReservedWordsAsFunctionNames'
        'PSAvoidSemicolonsAsLineTerminators'
        'PSAvoidShouldContinueWithoutForce'
        'PSAvoidUsingAllowUnencryptedAuthentication'
        'PSAvoidUsingBrokenHashAlgorithms'
        'PSAvoidUsingCmdletAliases'
        'PSAvoidUsingComputerNameHardcoded'
        'PSAvoidUsingConvertToSecureStringWithPlainText'
        'PSAvoidUsingDeprecatedManifestFields'
        'PSAvoidUsingDoubleQuotesForConstantString'
        'PSAvoidUsingEmptyCatchBlock'
        'PSAvoidUsingInvokeExpression'
        'PSAvoidUsingPlainTextForPassword'
        'PSAvoidUsingPositionalParameters'
        'PSAvoidUsingUsernameAndPasswordParams'
        'PSAvoidUsingWMICmdlet'
        'PSAvoidUsingWriteHost'
        'PSDSCDscExamplesPresent'
        'PSDSCDscTestsPresent'
        'PSDSCReturnCorrectTypesForDSCFunctions'
        'PSDSCStandardDSCFunctionsInResource'
        'PSDSCUseIdenticalMandatoryParametersForDSC'
        'PSDSCUseIdenticalParametersForDSC'
        'PSDSCUseVerboseMessageInDSCResource'
        'PSMisleadingBacktick'
        'PSMissingModuleManifestField'
        'PSPlaceCloseBrace'
        'PSPlaceOpenBrace'
        'PSPossibleIncorrectComparisonWithNull'
        'PSPossibleIncorrectUsageOfAssignmentOperator'
        'PSPossibleIncorrectUsageOfRedirectionOperator'
        'PSProvideCommentHelp'
        'PSReservedCmdletChar'
        'PSReservedParams'
        'PSReviewUnusedParameter'
        'PSShouldProcess'
        'PSUseApprovedVerbs'
        'PSUseBOMForUnicodeEncodedFile'
        'PSUseCmdletCorrectly'
        'PSUseConsistentIndentation'
        'PSUseConsistentParameterSetName'
        'PSUseConsistentParametersKind'
        'PSUseConsistentWhitespace'
        'PSUseCorrectCasing'
        'PSUseDeclaredVarsMoreThanAssignments'
        'PSUseLiteralInitializerForHashtable'
        'PSUseOutputTypeCorrectly'
        'PSUsePSCredentialType'
        'PSUseProcessBlockForPipelineCommand'
        'PSUseShouldProcessForStateChangingFunctions'
        'PSUseSingleValueFromPipelineParameter'
        'PSUseSingularNouns'
        'PSUseSupportsShouldProcess'
        'PSUseToExportFieldsInManifest'
        'PSUseUTF8EncodingForHelpFile'
        'PSUseUsingScopeModifierInNewRunspaces'
    )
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
