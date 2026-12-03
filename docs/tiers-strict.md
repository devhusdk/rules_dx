# Strict tiers

This page shows what each lint and format tool checks on top of the standard tier. Strict is the default tier.

## Pick the tier

1. Open `dx.toml` at the root of your workspace, the folder that holds `MODULE.bazel`. Create it if it is missing.
2. Set `tier`:

   ```toml
   schema_version = 1
   tier = "strict"
   ```

3. Run `tools/dx config <tool>`, such as `tools/dx config ruff`, to see the files that tool now reads.

Without `dx.toml`, every tool runs at the strict tier. Set `tier = "standard"` to opt down. To give one family, such as `rust`, its own tier, set `tier` under `[families.rust]`. The [config reference](cli/commands/config.md#dxtoml) lists every key.

To change a single setting, edit the tool's own config file at the root of your repo. The [quality page](cli/commands/quality.md) lists the file each tool reads.

## Tools

Each section below is a diff from the standard config of one tool to its strict config. Each tier file is complete on its own, so the diff is the whole difference. Each section names the tool, where its tier config comes from, and the native config file you edit to change it. This page is generated. To refresh it, run `bazel run //docs:update_tiers`.

### biome

Source: dx. Native file: `biome.json`.

```diff
--- a/core/quality/tiers/biome/strict.json
+++ b/core/quality/tiers/biome/strict.json
@@ -12,6 +12,7 @@
 				"noHeaderScope": "error",
 				"noInteractiveElementToNoninteractiveRole": "error",
 				"noLabelWithoutControl": "error",
+				"noNoninteractiveElementInteractions": "error",
 				"noNoninteractiveElementToInteractiveRole": "error",
 				"noNoninteractiveTabindex": "error",
 				"noPositiveTabindex": "error",
@@ -46,13 +47,25 @@
 				"noArguments": "error",
 				"noBannedTypes": "error",
 				"noCommaOperator": "error",
+				"noDivRegex": "error",
 				"noEmptyTypeParameters": "error",
+				"noExcessiveCognitiveComplexity": "error",
+				"noExcessiveLinesPerFunction": "error",
+				"noExcessiveNestedCallbacks": "error",
+				"noExcessiveNestedTestSuites": "error",
+				"noExcessiveSelectorClasses": "error",
 				"noExtraBooleanCast": "error",
 				"noFlatMapIdentity": "error",
+				"noForEach": "error",
+				"noImplicitCoercions": "error",
 				"noImportantStyles": "error",
+				"noPlaywrightUselessAwait": "error",
+				"noRedundantDefaultExport": "error",
 				"noStaticOnlyClass": "error",
 				"noThisInStatic": "error",
+				"noUnnecessaryTemplateExpression": "error",
 				"noUselessCatch": "error",
+				"noUselessCatchBinding": "error",
 				"noUselessConstructor": "error",
 				"noUselessContinue": "error",
 				"noUselessEmptyExport": "error",
@@ -61,20 +74,37 @@
 				"noUselessLabel": "error",
 				"noUselessLoneBlockStatements": "error",
 				"noUselessRename": "error",
+				"noUselessReturn": "error",
+				"noUselessStringConcat": "error",
 				"noUselessStringRaw": "error",
 				"noUselessSwitchCase": "error",
 				"noUselessTernary": "error",
 				"noUselessThisAlias": "error",
 				"noUselessTypeConstraint": "error",
+				"noUselessUndefined": "error",
 				"noUselessUndefinedInitialization": "error",
+				"noVoid": "error",
+				"useArrayFind": "error",
+				"useArraySome": "error",
+				"useArrowFunction": "error",
 				"useDateNow": "error",
 				"useFlatMap": "error",
 				"useIndexOf": "error",
+				"useLiteralKeys": "error",
+				"useMathMinMax": "error",
+				"useMaxParams": "error",
+				"useNumericLiterals": "error",
 				"useOptionalChain": "error",
 				"useRegexLiterals": "error",
-				"useSimpleNumberKeys": "error"
+				"useRegexpTest": "error",
+				"useSimpleNumberKeys": "error",
+				"useSimplifiedLogicExpression": "error",
+				"useWhile": "error"
 			},
 			"correctness": {
+				"noBeforeInteractiveScriptOutsideDocument": "error",
+				"noChildrenProp": "error",
+				"noComponentHookFactories": "error",
 				"noConstAssign": "error",
 				"noConstantCondition": "error",
 				"noConstantMathMinMaxClamp": "error",
@@ -82,6 +112,7 @@
 				"noDuplicateArgumentNames": "error",
 				"noDuplicateAttributes": "error",
 				"noDuplicateEnumValueNames": "error",
+				"noDuplicateFieldDefinitionNames": "error",
 				"noDuplicateInputFieldNames": "error",
 				"noDuplicateVariableNames": "error",
 				"noEmptyCharacterClassInRegex": "error",
@@ -95,14 +126,25 @@
 				"noInvalidGridAreas": "error",
 				"noInvalidPositionAtImportRule": "error",
 				"noInvalidUseBeforeDeclaration": "error",
+				"noJsxNamespace": "error",
 				"noMissingVarFunction": "error",
+				"noNestedComponentDefinitions": "error",
+				"noNextAsyncClientComponent": "error",
 				"noNonoctalDecimalEscape": "error",
+				"noPlaywrightMissingAwait": "error",
 				"noPrecisionLoss": "error",
+				"noPrivateImports": "error",
+				"noProcessGlobal": "error",
+				"noQwikUseVisibleTask": "error",
+				"noReactNativeRawText": "error",
+				"noReactPropAssignments": "error",
 				"noRenderReturnValue": "error",
 				"noSelfAssign": "error",
 				"noSetterReturn": "error",
+				"noSolidDestructuredProps": "error",
 				"noStringCaseMismatch": "error",
 				"noSwitchDeclarations": "error",
+				"noUndeclaredVariables": "error",
 				"noUnknownFunction": "error",
 				"noUnknownMediaFeatureName": "error",
 				"noUnknownProperty": "error",
@@ -123,125 +165,664 @@
 				"noUnusedVariables": "error",
 				"noVoidElementsWithChildren": "error",
 				"noVoidTypeReturn": "error",
+				"noVueDataObjectDeclaration": "error",
+				"noVueDuplicateKeys": "error",
+				"noVueImportCompilerMacros": "error",
+				"noVueRefAsOperand": "error",
+				"noVueReservedKeys": "error",
+				"noVueReservedProps": "error",
+				"noVueSetupPropsReactivityLoss": "error",
+				"noVueVIfWithVFor": "error",
+				"noVueVOnNumberValues": "error",
 				"useExhaustiveDependencies": "error",
 				"useGraphqlNamedOperations": "error",
 				"useHookAtTopLevel": "error",
+				"useImageSize": "error",
+				"useImportExtensions": "error",
+				"useInlineScriptId": "error",
 				"useIsNan": "error",
+				"useJsonImportAttributes": "error",
 				"useJsxKeyInIterable": "error",
 				"useLoneAnonymousOperation": "error",
 				"useParseIntRadix": "error",
+				"usePlaywrightValidDescribeCallback": "error",
+				"useQwikClasslist": "error",
+				"useQwikLoaderLocation": "error",
+				"useQwikMethodUsage": "error",
+				"useQwikValidLexicalScope": "error",
+				"useReactAsyncServerFunction": "error",
+				"useReactNativePlatformComponents": "error",
+				"useSingleJsDocAsterisk": "error",
+				"useUniqueElementIds": "error",
 				"useValidForDirection": "error",
 				"useValidTypeof": "error",
+				"useVueVForKey": "error",
+				"useVueValidTemplateRoot": "error",
+				"useVueValidVBind": "error",
+				"useVueValidVCloak": "error",
+				"useVueValidVElse": "error",
+				"useVueValidVElseIf": "error",
+				"useVueValidVFor": "error",
+				"useVueValidVHtml": "error",
+				"useVueValidVIf": "error",
+				"useVueValidVOn": "error",
+				"useVueValidVOnce": "error",
+				"useVueValidVPre": "error",
+				"useVueValidVText": "error",
 				"useYield": "error"
 			},
 			"performance": {
 				"noAccumulatingSpread": "error",
-				"noDynamicNamespaceImportAccess": "error"
+				"noAwaitInLoops": "error",
+				"noBarrelFile": "error",
+				"noDelete": "error",
+				"noDynamicNamespaceImportAccess": "error",
+				"noImgElement": "error",
+				"noJsxPropsBind": "error",
+				"noNamespaceImport": "error",
+				"noReExportAll": "error",
+				"noSyncScripts": "error",
+				"noUnwantedPolyfillio": "error",
+				"useDomNodeTextContent": "error",
+				"useGoogleFontPreconnect": "error",
+				"useSolidForComponent": "error",
+				"useTopLevelRegex": "error",
+				"useVueVapor": "error"
 			},
 			"security": {
 				"noBlankTarget": "error",
+				"noDangerouslySetInnerHtml": "error",
+				"noDangerouslySetInnerHtmlWithChildren": "error",
 				"noGlobalEval": "error",
-				"noScriptUrl": "error"
+				"noScriptUrl": "error",
+				"noSecrets": "error",
+				"useIframeSandbox": "error"
+			},
+			"style": {
+				"noCommonJs": "error",
+				"noContinue": "error",
+				"noDefaultExport": "error",
+				"noDescendingSpecificity": "error",
+				"noDoneCallback": "error",
+				"noEnum": "error",
+				"noExcessiveClassesPerFile": "error",
+				"noExcessiveLinesPerFile": "error",
+				"noExportedImports": "error",
+				"noHeadElement": "error",
+				"noHexColors": "error",
+				"noImplicitBoolean": "error",
+				"noIncrementDecrement": "error",
+				"noInlineStyles": "error",
+				"noJsxLiterals": "error",
+				"noMagicNumbers": "error",
+				"noMultiAssign": "error",
+				"noMultilineString": "error",
+				"noNamespace": "error",
+				"noNegationElse": "error",
+				"noNestedTernary": "error",
+				"noNonNullAssertion": "error",
+				"noParameterAssign": "error",
+				"noParameterProperties": "error",
+				"noPlaywrightElementHandle": "error",
+				"noPlaywrightEval": "error",
+				"noPlaywrightWaitForSelector": "error",
+				"noProcessEnv": "error",
+				"noReactNativeLiteralColors": "error",
+				"noRootType": "error",
+				"noShoutyConstants": "error",
+				"noSubstr": "error",
+				"noTernary": "error",
+				"noTopLevelLiterals": "error",
+				"noUnusedTemplateLiteral": "error",
+				"noUselessElse": "error",
+				"noValueAtRule": "error",
+				"noVueOptionsApi": "error",
+				"noYodaExpression": "error",
+				"useArrayLiterals": "error",
+				"useAsConstAssertion": "error",
+				"useAtIndex": "error",
+				"useBlockStatements": "error",
+				"useCollapsedElseIf": "error",
+				"useCollapsedIf": "error",
+				"useComponentExportOnlyModules": "error",
+				"useConsistentArrayType": "error",
+				"useConsistentArrowReturn": "error",
+				"useConsistentBuiltinInstantiation": "error",
+				"useConsistentCurlyBraces": "error",
+				"useConsistentEnumValueType": "error",
+				"useConsistentGraphqlDescriptions": "error",
+				"useConsistentMemberAccessibility": "error",
+				"useConsistentMethodSignatures": "error",
+				"useConsistentObjectDefinitions": "error",
+				"useConsistentTestIt": "error",
+				"useConsistentTypeDefinitions": "error",
+				"useConst": "error",
+				"useDefaultParameterLast": "error",
+				"useDefaultSwitchClause": "error",
+				"useDeprecatedReason": "error",
+				"useDestructuring": "error",
+				"useDomQuerySelector": "error",
+				"useEnumInitializers": "error",
+				"useErrorCause": "error",
+				"useExplicitLengthCheck": "error",
+				"useExponentiationOperator": "error",
+				"useExportType": "error",
+				"useExportsLast": "error",
+				"useFilenamingConvention": "error",
+				"useForOf": "error",
+				"useFragmentSyntax": "error",
+				"useGlobalThis": "error",
+				"useGraphqlNamingConvention": "error",
+				"useGroupedAccessorPairs": "error",
+				"useImportType": "error",
+				"useImportsFirst": "error",
+				"useInputName": "error",
+				"useLiteralEnumMembers": "error",
+				"useLoneExecutableDefinition": "error",
+				"useNamedCaptureGroup": "error",
+				"useNamingConvention": "error",
+				"useNodeAssertStrict": "error",
+				"useNodejsImportProtocol": "error",
+				"useNumberNamespace": "error",
+				"useNumericSeparators": "error",
+				"useObjectSpread": "error",
+				"useReactFunctionComponents": "error",
+				"useReadonlyClassProperties": "error",
+				"useReduceTypeParameter": "error",
+				"useSelfClosingElements": "error",
+				"useShorthandAssign": "error",
+				"useShorthandFunctionType": "error",
+				"useSingleVarDeclarator": "error",
+				"useSpreadOverApply": "error",
+				"useSymbolDescription": "error",
+				"useTemplate": "error",
+				"useTestHooksInOrder": "error",
+				"useTestHooksOnTop": "error",
+				"useThisInClassMethods": "error",
+				"useThrowNewError": "error",
+				"useThrowOnlyError": "error",
+				"useTrimStartEnd": "error",
+				"useUnicodeRegex": "error",
+				"useUnifiedTypeSignatures": "error",
+				"useVarsOnTop": "error",
+				"useVueConsistentDefinePropsDeclaration": "error",
+				"useVueConsistentVBindStyle": "error",
+				"useVueConsistentVOnStyle": "error",
+				"useVueDefineMacrosOrder": "error",
+				"useVueHyphenatedAttributes": "error",
+				"useVueMultiWordComponentNames": "error",
+				"useVueNextTickPromise": "error"
 			},
 			"suspicious": {
+				"noAlert": "error",
 				"noApproximativeNumericConstant": "error",
+				"noArrayIndexKey": "error",
 				"noAssignInExpressions": "error",
 				"noAsyncPromiseExecutor": "error",
 				"noBiomeFirstException": "error",
+				"noBitwiseOperators": "error",
 				"noCatchAssign": "error",
 				"noClassAssign": "error",
 				"noCommentText": "error",
 				"noCompareNegZero": "error",
+				"noConditionalExpect": "error",
 				"noConfusingLabels": "error",
 				"noConfusingVoidType": "error",
+				"noConsole": "error",
 				"noConstEnum": "error",
 				"noConstantBinaryExpressions": "error",
 				"noControlCharactersInRegex": "error",
 				"noDebugger": "error",
+				"noDeprecatedImports": "error",
 				"noDeprecatedMediaType": "error",
 				"noDocumentCookie": "error",
+				"noDocumentImportInPage": "error",
 				"noDoubleEquals": "error",
+				"noDrizzleDeleteWithoutWhere": "error",
+				"noDrizzleUpdateWithoutWhere": "error",
 				"noDuplicateAtImportRules": "error",
 				"noDuplicateCase": "error",
 				"noDuplicateClassMembers": "error",
 				"noDuplicateCustomProperties": "error",
+				"noDuplicateDependencies": "error",
 				"noDuplicateElseIf": "error",
 				"noDuplicateEnumValues": "error",
 				"noDuplicateFields": "error",
 				"noDuplicateFontNames": "error",
+				"noDuplicateGraphqlOperationName": "error",
 				"noDuplicateJsxProps": "error",
 				"noDuplicateObjectKeys": "error",
 				"noDuplicateParameters": "error",
 				"noDuplicateProperties": "error",
+				"noDuplicateSelectors": "error",
 				"noDuplicateSelectorsKeyframeBlock": "error",
 				"noDuplicateTestHooks": "error",
 				"noDuplicatedSpreadProps": "error",
 				"noEmptyBlock": "error",
+				"noEmptyBlockStatements": "error",
 				"noEmptyInterface": "error",
+				"noEmptyObjectKeys": "error",
+				"noEmptySource": "error",
 				"noEqualsToNull": "error",
 				"noEvolvingTypes": "error",
 				"noExplicitAny": "error",
+				"noExportsInTest": "error",
 				"noExtraNonNullAssertion": "error",
 				"noFallthroughSwitchClause": "error",
 				"noFocusedTests": "error",
+				"noForIn": "error",
 				"noFunctionAssign": "error",
 				"noGlobalAssign": "error",
 				"noGlobalIsFinite": "error",
 				"noGlobalIsNan": "error",
+				"noHeadImportInDocument": "error",
+				"noIdenticalTestTitle": "error",
 				"noImplicitAnyLet": "error",
 				"noImportAssign": "error",
+				"noImportCycles": "error",
 				"noImportantInKeyframe": "error",
 				"noIrregularWhitespace": "error",
+				"noJsxLeakedDollar": "error",
 				"noLabelVar": "error",
 				"noLeakedRender": "error",
+				"noLoopFunc": "error",
 				"noMisleadingCharacterClass": "error",
 				"noMisleadingInstantiator": "error",
 				"noMisplacedAssertion": "error",
 				"noMisrefactoredShorthandAssign": "error",
+				"noNestedPromises": "error",
 				"noNonNullAssertedOptionalChain": "error",
 				"noOctalEscape": "error",
 				"noParametersOnlyUsedInRecursion": "error",
+				"noPlaywrightForceOption": "error",
+				"noPlaywrightNetworkidle": "error",
+				"noPlaywrightPagePause": "error",
+				"noPlaywrightWaitForNavigation": "error",
+				"noPlaywrightWaitForTimeout": "error",
 				"noProto": "error",
 				"noPrototypeBuiltins": "error",
 				"noQuickfixBiome": "error",
+				"noReactForwardRef": "error",
+				"noReactNativeDeepImports": "error",
+				"noReactSpecificProps": "error",
+				"noReactStringRefs": "error",
 				"noRedeclare": "error",
 				"noRedundantUseStrict": "error",
 				"noReturnAssign": "error",
 				"noSelfCompare": "error",
+				"noShadow": "error",
 				"noShadowRestrictedNames": "error",
 				"noShorthandPropertyOverrides": "error",
+				"noSkippedTests": "error",
 				"noSparseArray": "error",
 				"noSuspiciousSemicolonInJsx": "error",
 				"noTemplateCurlyInString": "error",
 				"noThenProperty": "error",
 				"noTsIgnore": "error",
 				"noUnassignedVariables": "error",
+				"noUndeclaredEnvVars": "error",
 				"noUnknownAtRules": "error",
+				"noUnknownAttribute": "error",
 				"noUnnecessaryConditions": "error",
 				"noUnsafeDeclarationMerging": "error",
 				"noUnsafeNegation": "error",
 				"noUnusedExpressions": "error",
 				"noUselessEscapeInString": "error",
 				"noUselessRegexBackrefs": "error",
+				"noVar": "error",
+				"noVueArrowFuncInWatch": "error",
 				"noWith": "error",
 				"useAdjacentOverloadSignatures": "error",
 				"useArraySortCompare": "error",
+				"useAwait": "error",
+				"useBaseline": "error",
 				"useBiomeIgnoreFolder": "error",
 				"useDefaultSwitchClauseLast": "error",
+				"useDeprecatedDate": "error",
 				"useErrorMessage": "error",
+				"useExpect": "error",
 				"useGetterReturn": "error",
 				"useGoogleFontDisplay": "error",
+				"useGuardForIn": "error",
 				"useIsArray": "error",
 				"useIterableCallbackReturn": "error",
-				"useNamespaceKeyword": "error"
+				"useNamespaceKeyword": "error",
+				"useNumberToFixedDigitsArgument": "error",
+				"useRequiredScripts": "error",
+				"useScopedStyles": "error",
+				"useStaticResponseMethods": "error",
+				"useStrictMode": "error"
 			},
 			"nursery": {
+				"noAccidentalBitwiseOperators": "error",
+				"noArgumentsCallerOrCallee": "error",
+				"noArrayMethodsOnArguments": "error",
+				"noArraySortForMinMax": "error",
+				"noAstroConflictingSetDirectives": "error",
+				"noAstroSetHtmlDirective": "error",
+				"noAwaitInPromiseMethods": "error",
+				"noBaseToString": "error",
+				"noBooleanSortComparator": "error",
+				"noBunModules": "error",
+				"noChainedComparison": "error",
+				"noConsoleSpaces": "error",
+				"noConstantComparisons": "error",
+				"noDanglingUnderscore": "error",
+				"noDoubleComparison": "error",
+				"noDuplicateMapKeys": "error",
+				"noDynamicDelete": "error",
+				"noEagerArrayMethodsInLoops": "error",
+				"noErasingOperation": "error",
+				"noExcessiveNestedBlocks": "error",
+				"noExcessiveStatementsPerFunction": "error",
+				"noExtendNative": "error",
 				"noFloatingPromises": "error",
 				"noImpliedEval": "error",
+				"noInvalidFileInputAccept": "error",
+				"noInvalidPropertyInitValue": "error",
+				"noInvalidRemoveEventListener": "error",
+				"noInvalidThis": "error",
+				"noJsonUnsafeValues": "error",
+				"noLateEventControl": "error",
+				"noMagicArrayFlatDepth": "error",
+				"noMapSpread": "error",
+				"noMeaninglessVoidOperator": "error",
+				"noMisleadingReturnType": "error",
+				"noMismatchedMapKey": "error",
+				"noMisplacedListElements": "error",
+				"noMissingScssInterpolation": "error",
+				"noMissingThrow": "error",
 				"noMisusedPromises": "error",
+				"noNegatedArrayPredicate": "error",
+				"noNegationInEqualityCheck": "error",
+				"noNestedSwitch": "error",
+				"noNestedTemplateLiterals": "error",
+				"noNewRequire": "error",
+				"noNonScalableViewport": "error",
+				"noNull": "error",
+				"noNumberArgumentOutOfRange": "error",
+				"noObjectConstructor": "error",
+				"noObjectLiteralComparison": "error",
+				"noObsoleteAttributes": "error",
+				"noObsoleteTags": "error",
+				"noOctal": "error",
+				"noPathConcat": "error",
+				"noPlaywrightNthMethods": "error",
+				"noPlaywrightUnsafeReferences": "error",
+				"noProcessExit": "error",
+				"noPromiseExecutorReturn": "error",
+				"noPseudoElementInFunctionalPseudoClass": "error",
+				"noReactObjectTypeAsDefaultProp": "error",
+				"noReturnArrayPush": "error",
+				"noReturnInFinally": "error",
 				"noSelfImport": "error",
-				"useAwaitThenable": "error"
+				"noSelfNestedLayer": "error",
+				"noSharedBranchCode": "error",
+				"noShortTimeValues": "error",
+				"noSinglePromiseInPromiseMethods": "error",
+				"noSubtractionComparison": "error",
+				"noSvelteAddEventListener": "error",
+				"noSvelteAtDebugTags": "error",
+				"noSvelteAtHtmlTags": "error",
+				"noSvelteBindValueOnCheckableInputs": "error",
+				"noSvelteClassDirective": "error",
+				"noSvelteExportLet": "error",
+				"noSvelteIgnoredUnsubscribe": "error",
+				"noSvelteInspect": "error",
+				"noSvelteInternal": "error",
+				"noSvelteLegacyConst": "error",
+				"noSvelteObjectInTextMustaches": "error",
+				"noSvelteUnnecessaryStateWrap": "error",
+				"noSvelteUselessDerivedBy": "error",
+				"noSyncMethods": "error",
+				"noTailwindArbitraryValue": "error",
+				"noTailwindLegacyUtilities": "error",
+				"noTailwindRawColors": "error",
+				"noTailwindRestyledComponents": "error",
+				"noTanstackQueryRestDestructuring": "error",
+				"noTanstackQueryVoidQueryFn": "error",
+				"noThisOutsideOfClass": "error",
+				"noUndeclaredClasses": "error",
+				"noUndeclaredCustomProperties": "error",
+				"noUninvokedArrayCallback": "error",
+				"noUnmodifiedLoopCondition": "error",
+				"noUnnecessaryStringTrim": "error",
+				"noUnreadableForOfExpression": "error",
+				"noUnreadableIife": "error",
+				"noUnsafeIframeSandbox": "error",
+				"noUnsafePlusOperands": "error",
+				"noUnsafeReturn": "error",
+				"noUnsafeTypeAssertion": "error",
+				"noUnsafeUnaryMinus": "error",
+				"noUnusedClasses": "error",
+				"noUselessAssignment": "error",
+				"noUselessAwait": "error",
+				"noUselessCall": "error",
+				"noUselessDateGetTime": "error",
+				"noUselessLengthCheck": "error",
+				"noUselessRecursion": "error",
+				"noUselessSplice": "error",
+				"noUselessTypeAssertion": "error",
+				"noUselessTypeConversion": "error",
+				"noVueBooleanDefault": "error",
+				"noVueChildContent": "error",
+				"noVueComputedPropertiesInData": "error",
+				"noVueDeprecatedConfigKeyCodes": "error",
+				"noVueDeprecatedDeleteSet": "error",
+				"noVueDeprecatedDestroyedLifecycle": "error",
+				"noVueDeprecatedEventsApi": "error",
+				"noVueDeprecatedFunctionalTemplate": "error",
+				"noVueDeprecatedHtmlElementIs": "error",
+				"noVueDeprecatedInlineTemplate": "error",
+				"noVueDeprecatedListeners": "error",
+				"noVueDeprecatedModelDefinition": "error",
+				"noVueDeprecatedPropsDefaultThis": "error",
+				"noVueDeprecatedRouterLinkTagProp": "error",
+				"noVueDeprecatedScopeAttribute": "error",
+				"noVueDeprecatedScopedSlots": "error",
+				"noVueDeprecatedSlotAttribute": "error",
+				"noVueDeprecatedSlotScope": "error",
+				"noVueDeprecatedVBindSync": "error",
+				"noVueDeprecatedVOnNativeModifier": "error",
+				"noVueExcessiveProps": "error",
+				"noVueLifecycleAfterAwait": "error",
+				"noVueLoneTemplate": "error",
+				"noVueMixin": "error",
+				"noVueMultipleObjectsInClass": "error",
+				"noVueMultipleSlotArgs": "error",
+				"noVueMutatingProps": "error",
+				"noVueRefObjectReactivityLoss": "error",
+				"noVueRequiredPropWithDefault": "error",
+				"noVueRestrictedCallAfterAwait": "error",
+				"noVueRestrictedVOn": "error",
+				"noVueRootVIf": "error",
+				"noVueShadowNativeEvents": "error",
+				"noVueSideEffectsInComputed": "error",
+				"noVueTemplateKey": "error",
+				"noVueTemplateShadow": "error",
+				"noVueTextareaMustache": "error",
+				"noVueThisInBeforeRouteEnter": "error",
+				"noVueThisInTemplate": "error",
+				"noVueUndeclaredDirectives": "error",
+				"noVueUndeclaredEmits": "error",
+				"noVueUndeclaredProperties": "error",
+				"noVueUndeclaredSlots": "error",
+				"noVueUnusedEmitDeclarations": "error",
+				"noVueUnusedRefs": "error",
+				"noVueUselessTemplateAttributes": "error",
+				"noVueUselessVBind": "error",
+				"noVueVForTemplateKeyOnChild": "error",
+				"noVueVHtml": "error",
+				"noVueVText": "error",
+				"noVueVTextVHtmlOnComponent": "error",
+				"noVueWatchAfterAwait": "error",
+				"noXorAsExponentiation": "error",
+				"noYamlBooleanKeys": "error",
+				"noZeroFractions": "error",
+				"noZeroLengthUnit": "error",
+				"useAccessorPairs": "error",
+				"useAstroClientOnlyDirectiveValue": "error",
+				"useAwaitThenable": "error",
+				"useBetterDomTraversing": "error",
+				"useBigintLiterals": "error",
+				"useBlockStatementOverIife": "error",
+				"useCapitalizedConstructors": "error",
+				"useConsistentBlockLang": "error",
+				"useConsistentHeadingLevel": "error",
+				"useConsistentJsonFileRead": "error",
+				"useConsistentLightnessNotation": "error",
+				"useConsistentObjectKeys": "error",
+				"useConsistentUnicodeBom": "error",
+				"useControlLabel": "error",
+				"useDisposables": "error",
+				"useExhaustiveSwitchCases": "error",
+				"useExpectToContain": "error",
+				"useExplicitType": "error",
+				"useFencedCodeLanguage": "error",
+				"useFlatMathMinMax": "error",
+				"useIncludes": "error",
+				"useIteratorZip": "error",
+				"useLayeredStyles": "error",
+				"useLogicalProperties": "error",
+				"useLowercaseTestTitle": "error",
+				"useMatchingFunctionName": "error",
+				"useMathAbs": "error",
+				"useMathTrunc": "error",
+				"useModernMathApis": "error",
+				"useNamedLayer": "error",
+				"useNextScriptForGoogleAnalytics": "error",
+				"useNullishCoalescing": "error",
+				"useObjectFromEntries": "error",
+				"usePackageJsonCpu": "error",
+				"usePackageJsonEngines": "error",
+				"usePackageJsonValidCpu": "error",
+				"usePackageJsonValidEngines": "error",
+				"usePromiseRejectErrors": "error",
+				"useReactCompiler": "error",
+				"useReactFunctionComponentDefinition": "error",
+				"useReactNamingConvention": "error",
+				"useReactNativeValidPlatformColors": "error",
+				"useRegexpExec": "error",
+				"useSetSize": "error",
+				"useSimplifiedBooleanReturn": "error",
+				"useSingleTopLevelHeading": "error",
+				"useStrictBooleanExpressions": "error",
+				"useStringStartsEndsWith": "error",
+				"useSvelteEventDispatcherTypes": "error",
+				"useSvelteKitResolve": "error",
+				"useSvelteKitRuneImports": "error",
+				"useSvelteReactiveClasses": "error",
+				"useSvelteRequireEachKey": "error",
+				"useSvelteShorthandDirective": "error",
+				"useSvelteStoreInitialValue": "error",
+				"useTailwindShorthandClasses": "error",
+				"useTailwindSortedClasses": "error",
+				"useTailwindStaticClassStrings": "error",
+				"useTailwindVariablesShorthand": "error",
+				"useTanstackQueryInfiniteQueryPropertyOrder": "error",
+				"useTanstackQueryStableQueryClient": "error",
+				"useTopLevelHeading": "error",
+				"useUnaryMinus": "error",
+				"useValidTestTitle": "error",
+				"useVueBaseImport": "error",
+				"useVueBlockOrder": "error",
+				"useVueBooleanPropTypeFirst": "error",
+				"useVueComponentIs": "error",
+				"useVueComputedPropertyReturn": "error",
+				"useVueConsistentBooleanPropStyle": "error",
+				"useVueConsistentDefineEmitsDeclaration": "error",
+				"useVueConsistentEventHyphenation": "error",
+				"useVueConsistentPropNameCasing": "error",
+				"useVueConsistentVForDelimiter": "error",
+				"useVueConsistentVSlotStyle": "error",
+				"useVueDefaultProp": "error",
+				"useVueDefineOptions": "error",
+				"useVueDefinePropsDestructuring": "error",
+				"useVueEmitValidator": "error",
+				"useVueEmitsValidatorReturn": "error",
+				"useVueMacroVariableName": "error",
+				"useVueMatchingComponentFileName": "error",
+				"useVueOneComponentPerFile": "error",
+				"useVuePropTypeConstructor": "error",
+				"useVueRenderReturn": "error",
+				"useVueSeparateStaticClass": "error",
+				"useVueSingleEventPayload": "error",
+				"useVueSlotNameCasing": "error",
+				"useVueSlotsAsFunctions": "error",
+				"useVueTemplateRef": "error",
+				"useVueToggleInsideTransition": "error",
+				"useVueTypedObjectProps": "error",
+				"useVueTypedProps": "error",
+				"useVueTypedRef": "error",
+				"useVueVModel": "error",
+				"useVueVOnExact": "error",
+				"useVueValidAttributeName": "error",
+				"useVueValidDefaultProp": "error",
+				"useVueValidDefineEmits": "error",
+				"useVueValidDefineOptions": "error",
+				"useVueValidDefineProps": "error",
+				"useVueValidNextTick": "error",
+				"useVueValidVIs": "error",
+				"useVueValidVMemo": "error",
+				"useVueValidVModel": "error",
+				"useVueValidVShow": "error",
+				"useVueValidVSlot": "error",
+				"useWhileLoopCondition": "error"
+			}
+		}
+	},
+	"overrides": [
+		{
+			"includes": [
+				"**/*.config.{js,mjs,cjs,ts,mts,cts}",
+				"**/*.config.*.{js,mjs,cjs,ts,mts,cts}",
+				"**/eslint*.{js,mjs,cjs,ts,mts,cts}",
+				"**/stylelint*.{js,mjs,cjs,ts,mts,cts}",
+				"**/*transform.{js,mjs,cjs,ts,mts,cts}",
+				"**/.*rc.{js,mjs,cjs}"
+			],
+			"linter": {
+				"rules": {
+					"style": {
+						"noDefaultExport": "off"
+					}
+				}
+			}
+		},
+		{
+			"includes": [
+				"**/*.test.{js,mjs,cjs,jsx,ts,mts,cts,tsx}",
+				"**/*.spec.{js,mjs,cjs,jsx,ts,mts,cts,tsx}",
+				"**/__tests__/**"
+			],
+			"javascript": {
+				"globals": [
+					"describe",
+					"it",
+					"test",
+					"expect",
+					"beforeAll",
+					"afterAll",
+					"beforeEach",
+					"afterEach",
+					"before",
+					"after",
+					"suite",
+					"suiteSetup",
+					"suiteTeardown",
+					"setup",
+					"teardown",
+					"context",
+					"specify",
+					"xdescribe",
+					"xit",
+					"xtest",
+					"fdescribe",
+					"fit",
+					"jest",
+					"vi"
+				]
 			}
 		}
-	}
+	]
 }
```

### buf

Source: dx. Native file: `buf.yaml`.

```diff
--- a/core/quality/tiers/buf/strict.yaml
+++ b/core/quality/tiers/buf/strict.yaml
@@ -2,6 +2,8 @@
 lint:
   use:
     - STANDARD
+    - COMMENTS
+    - UNARY_RPC
 breaking:
   use:
-    - WIRE_JSON
+    - FILE
```

### buildifier

Source: dx. Native file: `.buildifier.json`.

```diff
--- a/core/quality/tiers/buildifier/strict.json
+++ b/core/quality/tiers/buildifier/strict.json
@@ -1,3 +1,3 @@
 {
-	"warnings": "default"
+	"warnings": "all"
 }
```

### checkmake

Source: dx. Native file: `checkmake.ini`.

```diff
--- a/core/quality/tiers/checkmake/strict.ini
+++ b/core/quality/tiers/checkmake/strict.ini
@@ -1,5 +1,6 @@
 [maxbodylength]
-disabled=true
+disabled=false
+maxBodyLength=5
 
 [minphony]
 disabled=false
```

### cmakelint

Source: dx. Native file: `.cmakelintrc`.

```diff
--- a/core/quality/tiers/cmakelint/strict.cmakelintrc
+++ b/core/quality/tiers/cmakelint/strict.cmakelintrc
@@ -1,2 +1,2 @@
 # gersemi owns layout, so the whitespace and line length checks are off.
-filter=-linelength,-whitespace/eol,-whitespace/extra,-whitespace/indent,-whitespace/mismatch,-whitespace/newline,-whitespace/tabs,-convention/filename
+filter=-linelength,-whitespace/eol,-whitespace/extra,-whitespace/indent,-whitespace/mismatch,-whitespace/newline,-whitespace/tabs
```

### dart

Source: dx. Native file: `analysis_options.yaml`.

```diff
--- a/core/quality/tiers/dart/strict.yaml
+++ b/core/quality/tiers/dart/strict.yaml
@@ -1,53 +1,246 @@
+analyzer:
+  language:
+    strict-casts: true
+    strict-inference: true
+    strict-raw-types: true
 linter:
   rules:
+    - always_declare_return_types
+    - always_put_control_body_on_new_line
+    - always_put_required_named_parameters_first
+    - annotate_overrides
+    - annotate_redeclares
+    - async_return_with_no_await
+    - avoid_annotating_with_dynamic
+    - avoid_bool_literals_in_conditional_expressions
+    - avoid_catches_without_on_clauses
+    - avoid_catching_errors
+    - avoid_classes_with_only_static_members
+    - avoid_double_and_int_checks
     - avoid_dynamic_calls
     - avoid_empty_else
+    - avoid_equals_and_hash_code_on_mutable_classes
+    - avoid_escaping_inner_quotes
+    - avoid_field_initializers_in_const_classes
+    - avoid_function_literals_in_foreach_calls
+    - avoid_futureor_void
+    - avoid_implementing_value_types
+    - avoid_init_to_null
+    - avoid_js_rounded_ints
+    - avoid_multiple_declarations_per_line
+    - avoid_null_checks_in_equality_operators
+    - avoid_positional_boolean_parameters
+    - avoid_print
+    - avoid_private_typedef_functions
+    - avoid_redundant_argument_values
     - avoid_relative_lib_imports
+    - avoid_renaming_method_parameters
+    - avoid_return_types_on_setters
     - avoid_returning_null_for_void
+    - avoid_returning_this
+    - avoid_setters_without_getters
     - avoid_shadowing_type_parameters
+    - avoid_single_cascade_in_expression_statements
     - avoid_slow_async_io
     - avoid_type_to_string
     - avoid_types_as_parameter_names
+    - avoid_types_on_closure_parameters
+    - avoid_unnecessary_containers
+    - avoid_unused_constructor_parameters
     - avoid_void_async
-    - avoid_catching_errors
+    - avoid_web_libraries_in_flutter
     - await_only_futures
+    - camel_case_extensions
+    - camel_case_types
     - cancel_subscriptions
+    - cascade_invocations
     - cast_nullable_to_non_nullable
     - close_sinks
     - collection_methods_unrelated_type
+    - combinators_ordering
+    - comment_references
+    - conditional_uri_does_not_exist
+    - constant_identifier_names
     - control_flow_in_finally
+    - curly_braces_in_flow_control_structures
+    - dangling_library_doc_comments
     - depend_on_referenced_packages
+    - deprecated_consistency
+    - deprecated_member_use_from_same_package
+    - directives_ordering
     - discarded_futures
+    - document_ignores
     - empty_catches
+    - empty_constructor_bodies
+    - empty_container_bodies
     - empty_statements
+    - eol_at_end_of_file
     - exhaustive_cases
+    - file_names
+    - future_sync_value
     - hash_and_equals
     - implementation_imports
     - implicit_call_tearoffs
+    - implicit_reopen
+    - initialize_in_field_declaration
     - invalid_case_patterns
     - invalid_runtime_check_with_js_interop_types
+    - join_return_with_assignment
+    - leading_newlines_in_multiline_strings
+    - library_annotations
+    - library_names
+    - library_prefixes
+    - library_private_types_in_public_api
+    - lines_longer_than_80_chars
     - literal_only_boolean_expressions
+    - matching_super_parameters
+    - migrate_design_widgets
+    - missing_code_block_language_in_doc_comment
+    - missing_whitespace_between_adjacent_strings
     - no_adjacent_strings_in_list
+    - no_default_cases
     - no_duplicate_case_values
+    - no_dynamic_casts
+    - no_leading_underscores_for_library_prefixes
+    - no_leading_underscores_for_local_identifiers
+    - no_literal_bool_comparisons
     - no_logic_in_create_state
+    - no_raw_types
+    - no_runtimetype_tostring
+    - no_self_assignments
+    - no_wildcard_variable_uses
+    - non_constant_identifier_names
     - noop_primitive_operations
     - null_check_on_nullable_type_parameter
     - null_closures
+    - omit_obvious_local_variable_types
     - only_throw_errors
     - overridden_fields
+    - package_names
+    - package_prefixed_library_names
+    - parameter_assignments
+    - prefer_adjacent_string_concatenation
+    - prefer_asserts_in_initializer_lists
+    - prefer_asserts_with_message
+    - prefer_collection_literals
+    - prefer_conditional_assignment
+    - prefer_const_constructors
+    - prefer_const_constructors_in_immutables
+    - prefer_const_declarations
+    - prefer_const_literals_to_create_immutables
+    - prefer_constructors_over_static_methods
+    - prefer_contains
+    - prefer_expression_function_bodies
+    - prefer_final_fields
+    - prefer_final_in_for_each
+    - prefer_final_locals
+    - prefer_final_parameters
+    - prefer_for_elements_to_map_fromiterable
+    - prefer_foreach
+    - prefer_function_declarations_over_variables
+    - prefer_generic_function_type_aliases
+    - prefer_if_elements_to_conditional_expressions
+    - prefer_if_null_operators
+    - prefer_initializing_formals
+    - prefer_inlined_adds
+    - prefer_int_literals
+    - prefer_interpolation_to_compose_strings
+    - prefer_is_empty
+    - prefer_is_not_empty
+    - prefer_is_not_operator
+    - prefer_iterable_wheretype
+    - prefer_mixin
+    - prefer_null_aware_method_calls
+    - prefer_null_aware_operators
+    - prefer_relative_imports
+    - prefer_single_quotes
+    - prefer_spread_collections
     - prefer_typing_uninitialized_variables
+    - prefer_void_to_null
+    - provide_deprecation_message
+    - public_member_api_docs
     - recursive_getters
+    - remove_deprecations_in_breaking_versions
+    - require_trailing_commas
     - secure_pubspec_urls
+    - simple_directive_paths
+    - simplify_variable_pattern
+    - sized_box_for_whitespace
+    - sized_box_shrink_expand
+    - slash_for_doc_comments
+    - sort_child_properties_last
+    - sort_constructors_first
+    - sort_pub_dependencies
+    - sort_unnamed_constructors_first
+    - specify_nonobvious_local_variable_types
+    - specify_nonobvious_property_types
+    - strict_top_level_inference
+    - switch_on_type
     - test_types_in_equals
     - throw_in_finally
+    - tighten_type_of_initializing_formals
+    - type_annotate_public_apis
+    - type_init_formals
     - type_literal_in_constant_pattern
     - unawaited_futures
+    - unintended_html_in_doc_comment
+    - unnecessary_async
+    - unnecessary_await_in_return
+    - unnecessary_brace_in_string_interps
+    - unnecessary_breaks
+    - unnecessary_const
+    - unnecessary_const_in_enum_constructor
+    - unnecessary_constructor_name
+    - unnecessary_getters_setters
+    - unnecessary_ignore
+    - unnecessary_lambdas
+    - unnecessary_late
+    - unnecessary_library_directive
+    - unnecessary_library_name
+    - unnecessary_new
+    - unnecessary_null_aware_assignments
+    - unnecessary_null_aware_operator_on_extension_on_nullable
+    - unnecessary_null_checks
     - unnecessary_null_in_if_null_operators
+    - unnecessary_nullable_for_final_variable_declarations
+    - unnecessary_overrides
+    - unnecessary_parenthesis
+    - unnecessary_primary_constructor_body
+    - unnecessary_raw_strings
     - unnecessary_statements
+    - unnecessary_string_escapes
+    - unnecessary_string_interpolations
+    - unnecessary_this
+    - unnecessary_this_alias
+    - unnecessary_to_list_in_spreads
+    - unnecessary_type_name_in_constructor
+    - unnecessary_unawaited
+    - unnecessary_underscores
+    - unreachable_from_main
     - unrelated_type_equality_checks
-    - avoid_web_libraries_in_flutter
+    - unsafe_variance
     - use_build_context_synchronously
+    - use_colored_box
+    - use_declaring_parameters
+    - use_decorated_box
+    - use_enums
+    - use_full_hex_values_for_flutter_colors
+    - use_function_type_syntax_for_parameters
+    - use_if_null_to_convert_nulls_to_bools
+    - use_is_even_rather_than_modulo
+    - use_key_in_widget_constructors
+    - use_late_for_private_fields_and_variables
+    - use_named_constants
+    - use_null_aware_elements
+    - use_raw_strings
     - use_rethrow_when_possible
+    - use_setters_to_change_properties
+    - use_string_buffers
+    - use_string_in_part_of_directives
+    - use_super_parameters
+    - use_test_throws_matchers
+    - use_to_and_as_if_applicable
+    - use_truncating_division
     - valid_regexps
+    - var_with_no_type_annotation
     - void_checks
-    - prefer_void_to_null
```

### docstrfmt

Source: dx. Native file: `docstrfmt.toml`.

```diff
--- a/core/quality/tiers/docstrfmt/strict.toml
+++ b/core/quality/tiers/docstrfmt/strict.toml
@@ -2,4 +2,5 @@
 bullet-list-marker = "-"
 format-python-code-blocks = true
 indent-width = 3
-line-length = 88
+line-length = 80
+ordered-marker = "1"
```

### eslint

Source: dx. Native file: `eslint.config.mjs, eslint.config.js, eslint.config.cjs, eslint.config.ts, .eslintrc*`.

```diff
--- a/core/quality/tiers/eslint/strict.mjs
+++ b/core/quality/tiers/eslint/strict.mjs
@@ -1,7 +1,7 @@
 import { defineConfig } from "eslint/config";
 import globals from "globals";
 import tseslint from "typescript-eslint";
-import frameworks from "./frameworks.mjs";
+import frameworks, { strict as frameworkRules } from "./frameworks.mjs";
 
 const typed = process.env.DX_ESLINT_TYPED === "1";
 const typescriptFiles = ["**/*.ts", "**/*.tsx", "**/*.mts", "**/*.cts"];
@@ -23,13 +23,69 @@
 
 const core = {
 	"constructor-super": "error",
+	curly: "error",
 	eqeqeq: ["error", "always"],
+	"no-alert": "error",
+	"no-await-in-loop": "error",
+	"no-console": "error",
 	"no-eval": "error",
 	"no-implied-eval": "error",
 	"no-new-func": "error",
+	"no-param-reassign": ["error", { props: true }],
 	"no-restricted-syntax": ["error", ...testOnly],
 	"no-throw-literal": "error",
+	"no-var": "error",
+	"prefer-const": "error",
 	"prefer-promise-reject-errors": "error",
+	"require-atomic-updates": "error",
+	"require-await": "error",
+	"consistent-return": "error",
+	"no-else-return": "error",
+	"no-lonely-if": "error",
+	"no-nested-ternary": "error",
+	"no-negated-condition": "error",
+	"prefer-template": "error",
+	"object-shorthand": "error",
+	"prefer-arrow-callback": "error",
+	"prefer-object-spread": "error",
+	"no-useless-return": "error",
+	"no-useless-computed-key": "error",
+	"no-useless-concat": "error",
+	"no-useless-rename": "error",
+	"no-multi-assign": "error",
+	"no-unneeded-ternary": "error",
+	"no-lone-blocks": "error",
+	"no-labels": "error",
+	"no-new-wrappers": "error",
+	"no-new": "error",
+	"no-proto": "error",
+	"no-return-assign": "error",
+	"no-script-url": "error",
+	"no-sequences": "error",
+	"no-bitwise": "error",
+	"no-plusplus": "error",
+	radix: "error",
+	yoda: "error",
+	"prefer-exponentiation-operator": "error",
+	"no-extend-native": "error",
+	"no-extra-bind": "error",
+	"no-iterator": "error",
+	"no-caller": "error",
+	"no-multi-str": "error",
+	"no-octal-escape": "error",
+	"no-label-var": "error",
+	"no-undef-init": "error",
+	"no-shadow": "error",
+	"no-use-before-define": "error",
+	"no-loop-func": "error",
+	"default-param-last": "error",
+	"dot-notation": "error",
+	"init-declarations": "error",
+	"class-methods-use-this": "error",
+	"max-params": "error",
+	"no-empty-function": "error",
+	"prefer-destructuring": "error",
+	"no-magic-numbers": "error",
 	"for-direction": "error",
 	"getter-return": "error",
 	"no-async-promise-executor": "error",
@@ -118,22 +174,96 @@
 	"prefer-rest-params": "error",
 	"prefer-spread": "error",
 	"@typescript-eslint/await-thenable": "error",
-	"@typescript-eslint/switch-exhaustiveness-check": "error",
-	"@typescript-eslint/ban-ts-comment": "error",
+	"consistent-return": "off",
+	"@typescript-eslint/consistent-return": "error",
+	"no-shadow": "off",
+	"@typescript-eslint/no-shadow": "error",
+	"no-use-before-define": "off",
+	"@typescript-eslint/no-use-before-define": "error",
+	"no-loop-func": "off",
+	"@typescript-eslint/no-loop-func": "error",
+	"default-param-last": "off",
+	"@typescript-eslint/default-param-last": "error",
+	"dot-notation": "off",
+	"@typescript-eslint/dot-notation": "error",
+	"init-declarations": "off",
+	"@typescript-eslint/init-declarations": "error",
+	"class-methods-use-this": "off",
+	"@typescript-eslint/class-methods-use-this": "error",
+	"max-params": "off",
+	"@typescript-eslint/max-params": "error",
+	"no-empty-function": "off",
+	"@typescript-eslint/no-empty-function": "error",
+	"prefer-destructuring": "off",
+	"@typescript-eslint/prefer-destructuring": "error",
+	"no-magic-numbers": "off",
+	"@typescript-eslint/no-magic-numbers": "error",
+	"@typescript-eslint/strict-boolean-expressions": "error",
+	"@typescript-eslint/explicit-function-return-type": "error",
+	"@typescript-eslint/explicit-module-boundary-types": "error",
+	"@typescript-eslint/naming-convention": "error",
+	"@typescript-eslint/prefer-readonly": "error",
+	"@typescript-eslint/prefer-nullish-coalescing": "error",
+	"@typescript-eslint/array-type": "error",
+	"@typescript-eslint/class-literal-property-style": "error",
+	"@typescript-eslint/consistent-generic-constructors": "error",
+	"@typescript-eslint/consistent-indexed-object-style": "error",
+	"@typescript-eslint/consistent-type-assertions": "error",
+	"@typescript-eslint/consistent-type-definitions": "error",
+	"@typescript-eslint/explicit-member-accessibility": "error",
+	"@typescript-eslint/member-ordering": "error",
+	"@typescript-eslint/method-signature-style": "error",
+	"@typescript-eslint/no-inferrable-types": "error",
+	"@typescript-eslint/no-useless-empty-export": "error",
+	"@typescript-eslint/non-nullable-type-assertion-style": "error",
+	"@typescript-eslint/parameter-properties": "error",
+	"@typescript-eslint/prefer-enum-initializers": "error",
+	"@typescript-eslint/prefer-find": "error",
+	"@typescript-eslint/prefer-for-of": "error",
+	"@typescript-eslint/prefer-function-type": "error",
+	"@typescript-eslint/prefer-includes": "error",
+	"@typescript-eslint/prefer-optional-chain": "error",
+	"@typescript-eslint/prefer-regexp-exec": "error",
+	"@typescript-eslint/prefer-string-starts-ends-with": "error",
+	"@typescript-eslint/promise-function-async": "error",
+	"@typescript-eslint/require-array-sort-compare": "error",
+	"@typescript-eslint/no-unsafe-type-assertion": "error",
+	"@typescript-eslint/no-unnecessary-qualifier": "error",
+	"@typescript-eslint/no-unnecessary-parameter-property-assignment": "error",
+	"@typescript-eslint/no-confusing-non-null-assertion": "error",
+	"@typescript-eslint/adjacent-overload-signatures": "error",
+	"@typescript-eslint/consistent-type-imports": "error",
+	"@typescript-eslint/no-import-type-side-effects": "error",
+	"@typescript-eslint/switch-exhaustiveness-check": [
+		"error",
+		{ requireDefaultForNonUnion: true },
+	],
+	"@typescript-eslint/ban-ts-comment": [
+		"error",
+		{
+			minimumDescriptionLength: 10,
+		},
+	],
 	"no-array-constructor": "off",
 	"@typescript-eslint/no-array-constructor": "error",
 	"@typescript-eslint/no-array-delete": "error",
 	"@typescript-eslint/no-base-to-string": "error",
+	"@typescript-eslint/no-confusing-void-expression": "error",
 	"@typescript-eslint/no-deprecated": "error",
 	"@typescript-eslint/no-duplicate-enum-values": "error",
 	"@typescript-eslint/no-duplicate-type-constituents": "error",
+	"@typescript-eslint/no-dynamic-delete": "error",
 	"@typescript-eslint/no-empty-object-type": "error",
 	"@typescript-eslint/no-explicit-any": "error",
 	"@typescript-eslint/no-extra-non-null-assertion": "error",
+	"@typescript-eslint/no-extraneous-class": "error",
 	"@typescript-eslint/no-floating-promises": "error",
 	"@typescript-eslint/no-for-in-array": "error",
+	"@typescript-eslint/no-generated-empty-object-type": "error",
 	"no-implied-eval": "off",
 	"@typescript-eslint/no-implied-eval": "error",
+	"@typescript-eslint/no-invalid-void-type": "error",
+	"@typescript-eslint/no-meaningless-void-operator": "error",
 	"@typescript-eslint/no-misused-new": "error",
 	"@typescript-eslint/no-misused-promises": "error",
 	"@typescript-eslint/no-misused-spread": "error",
@@ -141,11 +271,18 @@
 	"@typescript-eslint/no-namespace": "error",
 	"@typescript-eslint/no-non-null-asserted-nullish-coalescing": "error",
 	"@typescript-eslint/no-non-null-asserted-optional-chain": "error",
+	"@typescript-eslint/no-non-null-assertion": "error",
 	"@typescript-eslint/no-redundant-type-constituents": "error",
 	"@typescript-eslint/no-require-imports": "error",
 	"@typescript-eslint/no-this-alias": "error",
+	"@typescript-eslint/no-unnecessary-boolean-literal-compare": "error",
+	"@typescript-eslint/no-unnecessary-condition": "error",
+	"@typescript-eslint/no-unnecessary-template-expression": "error",
+	"@typescript-eslint/no-unnecessary-type-arguments": "error",
 	"@typescript-eslint/no-unnecessary-type-assertion": "error",
 	"@typescript-eslint/no-unnecessary-type-constraint": "error",
+	"@typescript-eslint/no-unnecessary-type-conversion": "error",
+	"@typescript-eslint/no-unnecessary-type-parameters": "error",
 	"@typescript-eslint/no-unsafe-argument": "error",
 	"@typescript-eslint/no-unsafe-assignment": "error",
 	"@typescript-eslint/no-unsafe-call": "error",
@@ -160,19 +297,43 @@
 	"@typescript-eslint/no-unused-expressions": "error",
 	"no-unused-vars": "off",
 	"@typescript-eslint/no-unused-vars": "error",
+	"no-useless-constructor": "off",
+	"@typescript-eslint/no-useless-constructor": "error",
 	"@typescript-eslint/no-useless-default-assignment": "error",
 	"@typescript-eslint/no-wrapper-object-types": "error",
 	"no-throw-literal": "off",
 	"@typescript-eslint/only-throw-error": "error",
 	"@typescript-eslint/prefer-as-const": "error",
+	"@typescript-eslint/prefer-literal-enum-member": "error",
 	"@typescript-eslint/prefer-namespace-keyword": "error",
 	"prefer-promise-reject-errors": "off",
 	"@typescript-eslint/prefer-promise-reject-errors": "error",
+	"@typescript-eslint/prefer-reduce-type-parameter": "error",
+	"@typescript-eslint/prefer-return-this-type": "error",
 	"@typescript-eslint/related-getter-setter-pairs": "error",
 	"require-await": "off",
 	"@typescript-eslint/require-await": "error",
-	"@typescript-eslint/restrict-plus-operands": "error",
-	"@typescript-eslint/restrict-template-expressions": "error",
+	"@typescript-eslint/restrict-plus-operands": [
+		"error",
+		{
+			allowAny: false,
+			allowBoolean: false,
+			allowNullish: false,
+			allowNumberAndString: false,
+			allowRegExp: false,
+		},
+	],
+	"@typescript-eslint/restrict-template-expressions": [
+		"error",
+		{
+			allowAny: false,
+			allowBoolean: false,
+			allowNever: false,
+			allowNullish: false,
+			allowNumber: false,
+			allowRegExp: false,
+		},
+	],
 	"no-return-await": "off",
 	"@typescript-eslint/return-await": [
 		"error",
@@ -180,6 +341,7 @@
 	],
 	"@typescript-eslint/triple-slash-reference": "error",
 	"@typescript-eslint/unbound-method": "error",
+	"@typescript-eslint/unified-signatures": "error",
 	"@typescript-eslint/use-unknown-in-catch-callback-variable": "error",
 };
 
@@ -206,5 +368,6 @@
 			: {},
 	},
 	frameworks,
+	frameworkRules,
 	{ linterOptions: { reportUnusedDisableDirectives: "error" } },
 );
```

### gersemi

Source: dx. Native file: `.gersemirc`.

```diff
--- a/core/quality/tiers/gersemi/strict.yaml
+++ b/core/quality/tiers/gersemi/strict.yaml
@@ -2,5 +2,5 @@
 line_length: 80
 list_expansion: favour-inlining
 sort_order: case-sensitive
-unsafe: true
-warn_about_unknown_commands: false
+unsafe: false
+warn_about_unknown_commands: true
```

### hlint

Source: dx. Native file: `.hlint.yaml`.

```diff
--- a/core/quality/tiers/hlint/strict.yaml
+++ b/core/quality/tiers/hlint/strict.yaml
@@ -1,4 +1,14 @@
-- ignore: {}
+- group: {name: dollar, enabled: true}
+- group: {name: generalise, enabled: true}
+- group: {name: generalise-for-conciseness, enabled: true}
+- group: {name: partial, enabled: true}
+- group: {name: partial-strict, enabled: true}
+- group: {name: extra, enabled: true}
+- group: {name: teaching, enabled: true}
+- group: {name: future, enabled: true}
+- group: {name: use-lens, enabled: true}
+- group: {name: use-th-quotes, enabled: true}
+- warn: {name: Use explicit module export list}
 - functions:
     - {name: head, within: []}
     - {name: tail, within: []}
@@ -8,6 +18,7 @@
     - {name: "!!", within: []}
     - {name: read, within: []}
     - {name: undefined, within: []}
+    - {name: error, within: []}
     - {name: unsafePerformIO, within: []}
     - {name: unsafeCoerce, within: []}
     - {name: foldl1, within: []}
@@ -18,12 +29,16 @@
     - {name: trace, within: []}
     - {name: traceShow, within: []}
     - {name: traceM, within: []}
+- flags:
+    - default: false
 - modules:
     - {name: Debug.Trace, within: []}
     - {name: System.IO.Unsafe, within: []}
     - {name: Unsafe.Coerce, within: []}
 - error: {name: Avoid restricted function}
 - error: {name: Avoid restricted module}
+- error: {name: Avoid restricted extensions}
+- error: {name: Avoid restricted flags}
 - error: {name: Missing NOINLINE pragma}
 - error: {name: Take on a non-positive}
 - error: {name: Drop on a non-positive}
```

### lychee

Source: dx. Native file: `lychee.toml`.

```diff
--- a/core/quality/tiers/lychee/strict.toml
+++ b/core/quality/tiers/lychee/strict.toml
@@ -1,4 +1,4 @@
-# Link checks use lychee's defaults, written down so no other config is read.
-timeout = 20
-max_retries = 3
-max_redirects = 10
+# Fail sooner on slow or redirecting links.
+timeout = 10
+max_retries = 1
+max_redirects = 5
```

### mbake

Source: dx. Native file: `.bake.toml`.

```diff
--- a/core/quality/tiers/mbake/strict.toml
+++ b/core/quality/tiers/mbake/strict.toml
@@ -1,15 +1,15 @@
 [formatter]
 align_variable_assignments = false
-auto_insert_phony_declarations = false
+auto_insert_phony_declarations = true
 ensure_final_newline = true
 fix_missing_recipe_tabs = true
-group_phony_declarations = false
-indent_nested_conditionals = false
+group_phony_declarations = true
+indent_nested_conditionals = true
 max_consecutive_empty_lines = 2
 max_line_length = 120
 normalize_empty_lines = true
 normalize_line_continuations = true
-phony_at_top = false
+phony_at_top = true
 remove_trailing_whitespace = true
 space_after_colon = true
 space_around_assignment = true
```

### mix_format

Source: dx. Native file: `.formatter.exs`.

```diff
--- a/core/quality/tiers/mix_format/strict.exs
+++ b/core/quality/tiers/mix_format/strict.exs
@@ -1,4 +1,4 @@
-# mix format defaults, written down so no other .formatter.exs is read.
+# Shorter lines.
 [
-  line_length: 98
+  line_length: 80
 ]
```

### perltidy

Source: dx. Native file: `.perltidyrc`.

```diff
--- a/core/quality/tiers/perltidy/strict.perltidyrc
+++ b/core/quality/tiers/perltidy/strict.perltidyrc
@@ -1,3 +1,2 @@
-# perltidy defaults, written down so no other profile is read.
---indent-columns=4
---maximum-line-length=80
+# Perl Best Practices layout.
+--perl-best-practices
```

### psscriptanalyzer

Source: dx. Native file: `PSScriptAnalyzerSettings.psd1`.

```diff
--- a/core/quality/tiers/psscriptanalyzer/strict.psd1
+++ b/core/quality/tiers/psscriptanalyzer/strict.psd1
@@ -1,6 +1,8 @@
 @{
     IncludeDefaultRules = $true
     Rules               = @{
+        PSAvoidExclaimOperator     = @{ Enable = $true }
+        PSAvoidUsingWriteHost      = @{ Enable = $true }
         PSUseConsistentIndentation = @{ Enable = $true }
     }
 }
```

### pydoclint

Source: dx. Native file: `*.toml`.

```diff
--- a/core/quality/tiers/pydoclint/strict.toml
+++ b/core/quality/tiers/pydoclint/strict.toml
@@ -1,5 +1,11 @@
-# Numpy-style docstrings. Short docstrings are not checked.
+# Numpy-style docstrings. Every docstring is checked, including class attributes and yields.
 [tool.pydoclint]
 style = "numpy"
-skip-checking-short-docstrings = true
+skip-checking-short-docstrings = false
 check-arg-order = true
+check-class-attributes = true
+check-yield-types = true
+check-style-mismatch = true
+check-arg-defaults = true
+require-return-section-when-returning-nothing = true
+require-yield-section-when-yielding-nothing = true
```

### ruff

Source: dx. Native file: `ruff.toml, .ruff.toml`.

```diff
--- a/core/quality/tiers/ruff/strict.toml
+++ b/core/quality/tiers/ruff/strict.toml
@@ -1,108 +1,25 @@
 [lint]
-select = [
-  "S",
-  "PLE",
-  "PLW0120",
-  "PLW0127",
-  "PLW0128",
-  "PLW0129",
-  "PLW0131",
-  "PLW0133",
-  "PLW0177",
-  "PLW0245",
-  "PLW0406",
-  "PLW0602",
-  "PLW0642",
-  "PLW0711",
-  "PLW1501",
-  "PLW1507",
-  "PLW1508",
-  "PLW1509",
-  "PLW1510",
-  "PLW1641",
-  "PLW2101",
-  "PT010",
-  "PT011",
-  "PT015",
-  "PT017",
-  "PT025",
-  "PT026",
-  "PT030",
-  # syntax errors
-  "E902",
-  # pyflakes
-  "F401",
-  "F402",
-  "F403",
-  "F404",
-  "F405",
-  "F406",
-  "F407",
-  "F501",
-  "F502",
-  "F503",
-  "F504",
-  "F505",
-  "F506",
-  "F507",
-  "F508",
-  "F509",
-  "F521",
-  "F522",
-  "F523",
-  "F524",
-  "F525",
-  "F601",
-  "F602",
-  "F621",
-  "F622",
-  "F631",
-  "F632",
-  "F633",
-  "F634",
-  "F701",
-  "F702",
-  "F704",
-  "F706",
-  "F707",
-  "F722",
-  "F811",
-  "F821",
-  "F822",
-  "F823",
-  "F841",
-  "F842",
-  "F901",
-  # bugbear
-  "B002",
-  "B003",
-  "B004",
-  "B005",
-  "B006",
-  "B008",
-  "B012",
-  "B014",
-  "B015",
-  "B016",
-  "B017",
-  "B018",
-  "B019",
-  "B020",
-  "B021",
-  "B022",
-  "B023",
-  "B025",
-  "B026",
-  "B029",
-  "B030",
-  "B031",
-  "B032",
-  "B033",
-  "B034",
-  "B035",
-  "B039",
-  # deprecated APIs
-  "UP005",
+select = ["ALL"]
+ignore = [
+  "COM812",
+  "COM819",
+  "CPY001",
+  "D203",
+  "D213",
+  "D206",
+  "D300",
+  "INP001",
+  "Q000",
+  "Q001",
+  "Q002",
+  "Q003",
+  "Q004",
+  "S603",
+  "W191",
 ]
-ignore = ["S101", "S603"]
 preview = false
+
+[lint.per-file-ignores]
+"*_test.py" = ["S101", "ARG"]
+"test_*.py" = ["S101", "ARG"]
+"*.ipynb" = ["T201"]
```

### shfmt

Source: dx. Native file: `.editorconfig`.

```diff
--- a/core/quality/tiers/shfmt/strict.editorconfig
+++ b/core/quality/tiers/shfmt/strict.editorconfig
@@ -1,3 +1,4 @@
-# shfmt defaults, written down so no other .editorconfig is read.
+# Two-space indentation.
 [*]
-indent_style = tab
+indent_style = space
+indent_size = 2
```

### sqlfluff

Source: dx. Native file: `.sqlfluff`.

```diff
--- a/core/quality/tiers/sqlfluff/strict.cfg
+++ b/core/quality/tiers/sqlfluff/strict.cfg
@@ -1,3 +1,3 @@
 # The dialect comes from sql_library, not from this file.
 [sqlfluff]
-rules = layout, ambiguous, references, structure
+rules = all
```

### stylelint

Source: dx. Native file: `.stylelintrc.json, .stylelintrc*, stylelint.config.*`.

```diff
--- a/core/quality/tiers/stylelint/strict.json
+++ b/core/quality/tiers/stylelint/strict.json
@@ -5,8 +5,10 @@
 		"at-rule-descriptor-value-no-unknown": true,
 		"at-rule-no-deprecated": true,
 		"at-rule-no-unknown": true,
+		"at-rule-no-vendor-prefix": true,
 		"at-rule-prelude-no-invalid": [true, { "ignoreAtRules": ["media"] }],
 		"block-no-empty": true,
+		"block-no-redundant-nested-style-rules": true,
 		"color-no-invalid-hex": true,
 		"comment-no-empty": true,
 		"custom-property-no-missing-var-function": true,
@@ -15,15 +17,23 @@
 			true,
 			{ "ignore": ["consecutive-duplicates-with-different-syntaxes"] }
 		],
+		"declaration-block-no-redundant-longhand-properties": true,
 		"declaration-block-no-shorthand-property-overrides": true,
+		"declaration-no-important": true,
 		"declaration-property-value-keyword-no-deprecated": true,
 		"declaration-property-value-no-unknown": true,
 		"font-family-no-duplicate-names": true,
 		"font-family-no-missing-generic-family-keyword": true,
 		"function-calc-no-unspaced-operator": true,
+		"function-linear-gradient-no-nonstandard-direction": true,
+		"function-no-unknown": true,
+		"function-url-no-scheme-relative": true,
 		"keyframe-block-no-duplicate-selectors": true,
 		"keyframe-declaration-no-important": true,
+		"length-zero-no-unit": true,
+		"max-nesting-depth": 2,
 		"media-feature-name-no-unknown": true,
+		"media-feature-name-no-vendor-prefix": true,
 		"media-feature-name-value-no-unknown": true,
 		"media-query-no-invalid": true,
 		"media-type-no-deprecated": true,
@@ -37,6 +47,9 @@
 		"no-invalid-position-at-import-rule": true,
 		"no-invalid-position-declaration": true,
 		"no-irregular-whitespace": true,
+		"no-unknown-animations": true,
+		"no-unknown-custom-media": true,
+		"no-unknown-custom-properties": true,
 		"property-no-deprecated": true,
 		"property-no-unknown": [
 			true,
@@ -45,7 +58,12 @@
 				"ignoreSelectors": [":export", "/^:import/"]
 			}
 		],
+		"property-no-vendor-prefix": true,
 		"selector-anb-no-unmatchable": true,
+		"selector-no-deprecated": true,
+		"selector-no-invalid": true,
+		"selector-no-qualifying-type": true,
+		"selector-no-vendor-prefix": true,
 		"selector-pseudo-class-no-unknown": [
 			true,
 			{
@@ -60,13 +78,15 @@
 		],
 		"selector-pseudo-element-no-unknown": true,
 		"selector-type-no-unknown": [true, { "ignore": ["custom-elements"] }],
+		"shorthand-property-no-redundant-values": true,
 		"string-no-newline": [
 			true,
 			{ "ignore": ["at-rule-preludes", "declaration-values"] }
 		],
 		"syntax-string-no-invalid": true,
 		"unit-no-unknown": true,
-		"value-no-invalid": true
+		"value-no-invalid": true,
+		"value-no-vendor-prefix": true
 	},
 	"overrides": [
 		{ "files": ["*.scss"], "customSyntax": "postcss-scss" },
```

### taplo

Source: dx. Native file: `.taplo.toml`.

Same as the standard tier.

### tombi

Source: dx. Native file: `tombi.toml`.

```diff
--- a/core/quality/tiers/tombi/strict.toml
+++ b/core/quality/tiers/tombi/strict.toml
@@ -8,5 +8,10 @@
 indent-width = 2
 line-width = 80
 
+[lint.rules]
+dotted-keys-out-of-order = "error"
+key-empty = "error"
+tables-out-of-order = "error"
+
 [schema]
 enabled = false
```

### tsc

Source: dx. Native file: `tsconfig.json`.

```diff
--- a/core/quality/tiers/tsconfig/strict.json
+++ b/core/quality/tiers/tsconfig/strict.json
@@ -3,7 +3,15 @@
 		"strict": true,
 		"noUncheckedIndexedAccess": true,
 		"exactOptionalPropertyTypes": true,
+		"noUnusedLocals": true,
+		"noUnusedParameters": true,
 		"noFallthroughCasesInSwitch": true,
-		"noImplicitReturns": true
+		"noImplicitReturns": true,
+		"noImplicitOverride": true,
+		"allowUnreachableCode": false,
+		"allowUnusedLabels": false,
+		"noPropertyAccessFromIndexSignature": true,
+		"verbatimModuleSyntax": true,
+		"noUncheckedSideEffectImports": true
 	}
 }
```

### typos

Source: dx. Native file: `typos.toml`.

```diff
--- a/core/quality/tiers/typos/strict.toml
+++ b/core/quality/tiers/typos/strict.toml
@@ -1,5 +1,21 @@
 [default]
-locale = "en"
+locale = "en-us"
+check-filename = true
+check-file = true
 
 [files]
-extend-exclude = ["*.lock", "*.min.js", "*.svg"]
+ignore-hidden = false
+extend-exclude = [
+  ".git/",
+  "*.lock",
+  "*.min.css",
+  "*.min.js",
+  "*.map",
+  "*.pb.go",
+  "*.svg",
+  "*_pb2.py",
+  "go.sum",
+  "package-lock.json",
+  "pnpm-lock.yaml",
+  "yarn.lock",
+]
```

### yamlfmt

Source: dx. Native file: `.yamlfmt`.

Same as the standard tier.

### yamllint

Source: dx. Native file: `.yamllint`.

```diff
--- a/core/quality/tiers/yamllint/strict.yaml
+++ b/core/quality/tiers/yamllint/strict.yaml
@@ -1,6 +1,28 @@
 rules:
-  anchors: enable
-  key-duplicates: enable
+  anchors:
+    forbid-duplicated-anchors: true
+    forbid-undeclared-aliases: true
+    forbid-unused-anchors: true
+  comments:
+    require-starting-space: true
+  comments-indentation: enable
+  document-start: enable
+  empty-values: enable
+  float-values:
+    forbid-inf: true
+    forbid-nan: true
+    forbid-scientific-notation: true
+    require-numeral-before-decimal: true
+  key-duplicates:
+    forbid-duplicated-merge-keys: true
+  key-ordering: enable
+  new-line-at-end-of-file: enable
+  octal-values:
+    forbid-explicit-octal: true
+    forbid-implicit-octal: true
+  quoted-strings:
+    required: only-when-needed
+  trailing-spaces: enable
   truthy:
     allowed-values: ['true', 'false']
-    check-keys: false
+    check-keys: true
```
