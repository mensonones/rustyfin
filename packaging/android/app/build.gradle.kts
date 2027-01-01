plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

// Chave fixa de assinatura das releases (o workflow a monta a partir dos secrets do GitHub). Sem ela, vale a chave
// de debug da máquina, que muda de um computador para outro: o Android não atualiza um APK assinado por outra chave.
val chaveDoApk: String? = System.getenv("ANDROID_KEYSTORE_PATH")

// Lê a versão direto do Cargo.toml para que o APK nunca fique desalinhado do servidor.
val versaoRustyfin: String = rootProject.projectDir.parentFile.parentFile
    .resolve("Cargo.toml")
    .takeIf { it.isFile }
    ?.readLines()
    ?.firstNotNullOfOrNull { Regex("""^version\s*=\s*"([^"]+)"""").find(it.trim())?.groupValues?.get(1) }
    ?: "0.58.0"

android {
    namespace = "com.rustyfin.server"
    compileSdk = 36

    signingConfigs {
        chaveDoApk?.let { caminho ->
            getByName("debug") {
                storeFile = file(caminho)
                storePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("ANDROID_KEY_PASSWORD")
            }
        }
    }

    defaultConfig {
        applicationId = "com.rustyfin.server"
        minSdk = 28
        targetSdk = 36
        versionCode = 29
        versionName = versaoRustyfin

        ndk {
            abiFilters += "arm64-v8a"
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlinOptions {
        jvmTarget = "17"
    }

    packaging {
        jniLibs {
            useLegacyPackaging = true
            // Os executáveis já passaram por llvm-strip e validação do ELF.
            // Evita que o Gradle altere os bytes verificados pelo workflow.
            keepDebugSymbols += setOf("**/libffmpeg.so", "**/libffprobe.so")
        }
    }
}

dependencies {
    testImplementation("junit:junit:4.13.2")
    implementation("androidx.core:core-ktx:1.15.0")
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("com.google.android.material:material:1.12.0")
    implementation("com.google.zxing:core:3.5.3")
}
