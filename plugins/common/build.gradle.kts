plugins { `java-library` }
dependencies { api("com.google.code.gson:gson:2.13.2") }
// The same reviewed catalog is packaged into Paper and Velocity by common.jar.
tasks.processResources { from("../../locales") { into("locales") } }

val checkMessages = tasks.register<JavaExec>("checkMessages") {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.lkjsxc.lkjmc.common.MessagesTest")
    systemProperty("listingContract", rootProject.file("../tests/contracts/server-listing.json").absolutePath)
}
tasks.check { dependsOn(checkMessages) }
