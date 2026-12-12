// CI only: GitHub runners share IP addresses and Maven Central often answers
// them with "429 Too Many Requests". Google's mirror of Maven Central is tried
// first for every build (buildSrc and plugins included); the usual
// repositories stay as fallbacks.
val mirror = "https://maven-central.storage-download.googleapis.com/maven2/"

fun RepositoryHandler.mirrorFirst() {
    val repo = maven { url = uri(mirror); name = "MavenCentralMirror" }
    remove(repo)
    addFirst(repo)
}

beforeSettings {
    pluginManagement.repositories {
        mirrorFirst()
        gradlePluginPortal()
    }
}

allprojects {
    buildscript.repositories.mirrorFirst()
    repositories.mirrorFirst()
}
