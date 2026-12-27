plugins { java }
dependencies {
    implementation(project(":common"))
    compileOnly("io.papermc.paper:paper-api:26.2.build.129-stable")
    compileOnly("com.sk89q.worldedit:worldedit-bukkit:7.4.5")
    compileOnly("com.sk89q.worldguard:worldguard-bukkit:7.0.19")
}
tasks.register<Copy>("apiJars") {
    from(configurations.compileClasspath)
    into(layout.buildDirectory.dir("api"))
}
tasks.jar {
    dependsOn(configurations.runtimeClasspath)
    archiveFileName.set("lkjmc-paper.jar")
    duplicatesStrategy = DuplicatesStrategy.EXCLUDE
    from(configurations.runtimeClasspath.get().map { if (it.isDirectory) it else zipTree(it) })
    exclude("META-INF/*.SF", "META-INF/*.RSA", "META-INF/*.DSA", "module-info.class")
}

val checkTeamMenus = tasks.register<JavaExec>("checkTeamMenus") {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.lkjsxc.lkjmc.paper.TeamMenuPolicyTest")
}
val checkDirectory = tasks.register<JavaExec>("checkDirectory") {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.lkjsxc.lkjmc.paper.DirectoryRowsTest")
}
tasks.check { dependsOn(checkTeamMenus, checkDirectory) }

sourceSets.test { compileClasspath += configurations.compileClasspath.get() }
val checkJoinAvailable = tasks.register<JavaExec>("checkJoinAvailable") {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath + configurations.compileClasspath.get()
    mainClass.set("com.lkjsxc.lkjmc.paper.JoinAvailableTest")
}
tasks.check { dependsOn(checkJoinAvailable) }

tasks.processResources {
    from(rootProject.file("../worlds/lobby/manifest.json")) { rename { "lobby-manifest.json" } }
}
val checkLobby = tasks.register<JavaExec>("checkLobby") {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath
    mainClass.set("com.lkjsxc.lkjmc.paper.LobbyManifestTest")
    workingDir(rootProject.projectDir.parentFile)
}
tasks.check { dependsOn(checkLobby) }
val checkLobbyHandlers = tasks.register<JavaExec>("checkLobbyHandlers") {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath + configurations.compileClasspath.get()
    mainClass.set("com.lkjsxc.lkjmc.paper.LobbyHandlersTest")
    workingDir(rootProject.projectDir.parentFile)
}
tasks.check { dependsOn(checkLobbyHandlers) }
val checkPlayerState = tasks.register<JavaExec>("checkPlayerState") {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath + configurations.compileClasspath.get()
    mainClass.set("com.lkjsxc.lkjmc.paper.PlayerStateTest")
}
tasks.check { dependsOn(checkPlayerState) }
val checkPlayerRecords = tasks.register<JavaExec>("checkPlayerRecords") {
    dependsOn(tasks.testClasses)
    classpath = sourceSets["test"].runtimeClasspath + configurations.compileClasspath.get()
    mainClass.set("com.lkjsxc.lkjmc.paper.PlayerRecordsTest")
}
tasks.check { dependsOn(checkPlayerRecords) }
