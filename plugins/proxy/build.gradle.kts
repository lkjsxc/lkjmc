plugins { java }
dependencies {
    implementation(project(":common"))
    // The runtime pin is Velocity 4.3.1 (ops/component-candidates.json). Its published
    // API JAR is byte-identical to the cached 4.2.1-SNAPSHOT JAR (SHA-256 c0c662...),
    // and the offline CI image only has that coordinate. Keep the cached coordinate;
    // dependency-sha256.json pins the reviewed 4.3.1 API bytes.
    // Replace velocity-brigadier with released Mojang Brigadier for lockable compilation;
    // Velocity supplies Brigadier at runtime.
    for (configuration in listOf("compileOnly", "annotationProcessor")) {
        add(configuration, "com.velocitypowered:velocity-api:4.2.1-SNAPSHOT") {
            exclude(group = "com.velocitypowered", module = "velocity-brigadier")
        }
        add(configuration, "com.mojang:brigadier:1.3.10")
    }
    // The adapter uses Floodgate identity/link interfaces, not its runtime or old
    // transitive Geyser distribution. Floodgate supplies these classes at runtime.
    compileOnly("org.geysermc.floodgate:api:2.2.5-SNAPSHOT") { isTransitive = false }
}
tasks.register<Copy>("apiJars") {
    from(configurations.compileClasspath)
    into(layout.buildDirectory.dir("api"))
}
tasks.jar {
    dependsOn(configurations.runtimeClasspath)
    archiveFileName.set("lkjmc-velocity.jar")
    duplicatesStrategy = DuplicatesStrategy.EXCLUDE
    from(configurations.runtimeClasspath.get().map { if (it.isDirectory) it else zipTree(it) })
    exclude("META-INF/*.SF", "META-INF/*.RSA", "META-INF/*.DSA", "module-info.class")
}

val checkJoinPolicy = tasks.register<JavaExec>("checkJoinPolicy") {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.lkjsxc.lkjmc.proxy.JoinPolicyTest")
    systemProperty("listingContract", rootProject.file("../tests/contracts/server-listing.json").absolutePath)
}
tasks.check { dependsOn(checkJoinPolicy) }

// Exercise Velocity event handlers against the same provided APIs used in production.
sourceSets.test { compileClasspath += configurations.compileClasspath.get() }
val checkInitialConnection = tasks.register<JavaExec>("checkInitialConnection") {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath + configurations.compileClasspath.get()
    mainClass.set("com.lkjsxc.lkjmc.proxy.InitialConnectionTest")
    systemProperty("java.io.tmpdir", temporaryDir.absolutePath)
    jvmArgs("-XX:-UsePerfData")
}
tasks.check { dependsOn(checkInitialConnection) }

val checkPing = tasks.register<JavaExec>("checkPing") {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath + configurations.compileClasspath.get()
    mainClass.set("com.lkjsxc.lkjmc.proxy.PingTest")
}
tasks.check { dependsOn(checkPing) }

// What players read from the proxy, as plain lines. `-Psurfaces=<file>` writes them out for review.
val checkNotices = tasks.register<JavaExec>("checkNotices") {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath + configurations.compileClasspath.get()
    mainClass.set("com.lkjsxc.lkjmc.proxy.NoticesTest")
    providers.gradleProperty("surfaces").orNull?.let { systemProperty("surfaces", it) }
}
tasks.check { dependsOn(checkNotices) }
