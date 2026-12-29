kotlin {
    jvm()
    sourceSets {
        all { languageSettings.optIn("clock.Unsettled") }
        commonTest { languageSettings.optIn("clock.ForTests") }
    }
}
