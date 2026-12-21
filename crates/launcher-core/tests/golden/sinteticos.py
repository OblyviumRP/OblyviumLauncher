import json

art = lambda: {"url": "https://exemplo.invalid/x", "size": 1, "MD5": ""}


def mod(t, i, req=None, subs=None, **kw):
    m = {"id": i, "name": i.split(':')[1] if ':' in i else i, "type": t, "artifact": art()}
    if req is not None:
        m['required'] = req
    if subs:
        m['subModules'] = subs
    m.update(kw)
    return m


v1710 = {"id": "1.7.10", "assets": "1.7.10", "type": "release", "mainClass": "net.minecraft.client.main.Main",
 "minecraftArguments": "--username ${auth_player_name} --version ${version_name} --gameDir ${game_directory} --assetsDir ${assets_root} --assetIndex ${assets_index_name} --uuid ${auth_uuid} --accessToken ${auth_access_token} --userProperties ${user_properties} --userType ${user_type}",
 "libraries": [
  {"name": "com.google.guava:guava:15.0", "downloads": {"artifact": {"path": "com/google/guava/guava/15.0/guava-15.0.jar"}}},
  {"name": "tv.twitch:twitch:5.16", "downloads": {"artifact": {"path": "tv/twitch/twitch/5.16/twitch-5.16.jar"}}},
  {"name": "org.lwjgl.lwjgl:lwjgl-platform:2.9.1", "natives": {"linux": "natives-linux", "osx": "natives-osx", "windows": "natives-windows"}, "extract": {"exclude": ["META-INF/"]},
   "downloads": {"artifact": {"path": "org/lwjgl/lwjgl/lwjgl-platform/2.9.1/lwjgl-platform-2.9.1.jar"}, "classifiers": {"natives-windows": {"path": "org/lwjgl/lwjgl/lwjgl-platform/2.9.1/lwjgl-platform-2.9.1-natives-windows.jar"}, "natives-linux": {"path": "org/lwjgl/lwjgl/lwjgl-platform/2.9.1/lwjgl-platform-2.9.1-natives-linux.jar"}}}},
  {"name": "tv.twitch:twitch-platform:5.16", "rules": [{"action": "allow"}, {"action": "disallow", "os": {"name": "linux"}}], "natives": {"windows": "natives-windows-${arch}", "osx": "natives-osx"}, "extract": {"exclude": ["META-INF/", ".txt"]},
   "downloads": {"classifiers": {"natives-windows-64": {"path": "tv/twitch/twitch-platform/5.16/twitch-platform-5.16-natives-windows-64.jar"}, "natives-windows-32": {"path": "tv/twitch/twitch-platform/5.16/twitch-platform-5.16-natives-windows-32.jar"}}}},
  {"name": "ca.weblite:java-objc-bridge:1.0.0", "rules": [{"action": "allow", "os": {"name": "osx"}}], "downloads": {"artifact": {"path": "ca/weblite/java-objc-bridge/1.0.0/java-objc-bridge-1.0.0.jar"}}}
 ]}
json.dump(v1710, open('manifestos/1.7.10.json', 'w'), indent=1)
forge_vj = {"id": "1.7.10-Forge10.13.4.1614-1.7.10", "time": "2015-06-27T23:43:10+0000", "releaseTime": "1960-01-01T00:00:00-0700", "type": "release",
 "minecraftArguments": "--username ${auth_player_name} --version ${version_name} --gameDir ${game_directory} --assetsDir ${assets_root} --assetIndex ${assets_index_name} --uuid ${auth_uuid} --accessToken ${auth_access_token} --userProperties ${user_properties} --userType ${user_type} --tweakClass cpw.mods.fml.common.launcher.FMLTweaker",
 "mainClass": "net.minecraft.launchwrapper.Launch", "inheritsFrom": "1.7.10", "jar": "1.7.10", "minimumLauncherVersion": 13,
 "libraries": [{"name": "net.minecraftforge:forge:1.7.10-10.13.4.1614-1.7.10", "url": "http://files.minecraftforge.net/maven/"}, {"name": "net.minecraft:launchwrapper:1.12", "serverreq": True}]}
C = {"descricao": "Forge 1.7.10 antigo (version.json dentro do jar), LiteLoader com LiteMods, mods com submódulos, opcionais ligados e desligados, conta Microsoft, conectar ao entrar, Java 8.",
 "servidor": {"id": "antigo-1.7.10", "name": "Antigo", "description": "teste", "icon": "", "version": "1.0.0", "address": "antigo.exemplo.invalid:25570", "minecraftVersion": "1.7.10", "mainServer": False, "autoconnect": True,
  "modules": [
   mod("ForgeHosted", "net.minecraftforge:forge:1.7.10-10.13.4.1614-1.7.10:universal", subs=[
     mod("Library", "net.minecraft:launchwrapper:1.12"),
     mod("Library", "org.ow2.asm:asm-all:5.0.3", classpath=False),
     mod("Library", "com.google.guava:guava:17.0")]),
   mod("LiteLoader", "com.mumfrey:liteloader:1.7.10", subs=[
     mod("LiteMod", "com.exemplo:minimapa:1.0@litemod", req={"value": False}),
     mod("LiteMod", "com.exemplo:desligado:1.0@litemod", req={"value": False, "def": False})]),
   mod("ForgeMod", "com.exemplo:obrigatorio:1.0", subs=[
     mod("ForgeMod", "com.exemplo:sub:2.0:client"),
     mod("Library", "com.exemplo:lib-do-mod:3.0")]),
   mod("ForgeMod", "com.exemplo:opcional:1.0", req={"value": False, "def": False}),
   mod("ForgeMod", "com.exemplo:ligado:1.0", req={"value": False, "def": False}),
   {"id": "config-exemplo", "name": "config", "type": "File", "artifact": {"url": "https://exemplo.invalid/c", "size": 1, "MD5": "", "path": "config/exemplo.cfg"}}
  ]},
 "manifestos": {"common/versions/1.7.10/1.7.10.json": "1.7.10.json"},
 "modelos": {"nativos": {"META-INF/MANIFEST.MF": "m", "{jar}.dll": "d {jar}", "sub/{jar}.dll": "s", "{jar}.txt": "t"},
            "forge": {"version.json": json.dumps(forge_vj, indent=2), "cpw/mods/fml/Loader.class": "c"}},
 "zips": {"common/libraries/org/lwjgl/lwjgl/lwjgl-platform/2.9.1/lwjgl-platform-2.9.1-natives-windows.jar": "nativos",
         "common/libraries/tv/twitch/twitch-platform/5.16/twitch-platform-5.16-natives-windows-64.jar": "nativos",
         "common/libraries/net/minecraftforge/forge/1.7.10-10.13.4.1614-1.7.10/forge-1.7.10-10.13.4.1614-1.7.10-universal.jar": "forge"},
 "arquivos": {"common/libraries/com/mumfrey/liteloader/1.7.10/liteloader-1.7.10.jar": "ll"},
 "conta": {"type": "microsoft", "displayName": "Antigo", "uuid": "fedcba9876543210fedcba9876543210", "accessToken": "TOKEN-ANTIGO"},
 "perfil": None,
 "config": {"maxRAM": "3G", "autoConnect": True, "game": {"resWidth": 854, "resHeight": 480, "fullscreen": False},
   "mods": {"com.mumfrey:liteloader": {"value": True, "mods": {}}, "com.exemplo:obrigatorio": {"value": True, "mods": {}}, "com.exemplo:ligado": True}},
 "vac": True, "launcherVersion": "6.0.0"}
json.dump(C, open('casos/forge-1.7.10.json', 'w', encoding='utf8'), indent=1, ensure_ascii=False)

v1201 = {"id": "1.20.1", "assets": "5", "type": "release", "mainClass": "net.minecraft.client.main.Main",
 "arguments": {"game": ["--username", "${auth_player_name}", "--version", "${version_name}", "--gameDir", "${game_directory}", "--assetsDir", "${assets_root}", "--assetIndex", "${assets_index_name}", "--uuid", "${auth_uuid}", "--accessToken", "${auth_access_token}", "--clientId", "${clientid}", "--xuid", "${auth_xuid}", "--userType", "${user_type}", "--versionType", "${version_type}",
   {"rules": [{"action": "allow", "features": {"is_demo_user": True}}], "value": "--demo"},
   {"rules": [{"action": "allow", "features": {"has_custom_resolution": True}}], "value": ["--width", "${resolution_width}", "--height", "${resolution_height}"]},
   {"rules": [{"action": "allow", "features": {"has_quick_plays_support": True}}], "value": ["--quickPlayPath", "${quickPlayPath}"]}],
  "jvm": [{"rules": [{"action": "allow", "os": {"name": "osx"}}], "value": ["-XstartOnFirstThread"]},
   {"rules": [{"action": "allow", "os": {"name": "windows"}}], "value": "-XX:HeapDumpPath=MojangTricksIntelDriversForPerformance_javaw.exe_minecraft.exe.heapdump"},
   {"rules": [{"action": "allow", "os": {"name": "windows", "version": "^10\\."}}], "value": ["-Dos.name=Windows 10", "-Dos.version=10.0"]},
   {"rules": [{"action": "disallow", "os": {"name": "linux"}}], "value": "-Dnao.e.linux=1"},
   {"rules": [{"action": "allow", "os": {"arch": "x86"}}], "value": "-Xss1M"},
   "-Djava.library.path=${natives_directory}", "-Dminecraft.launcher.brand=${launcher_name}", "-Dminecraft.launcher.version=${launcher_version}", "-cp", "${classpath}"]},
 "libraries": [
  {"name": "com.mojang:logging:1.1.1", "downloads": {"artifact": {"path": "com/mojang/logging/1.1.1/logging-1.1.1.jar"}}},
  {"name": "org.lwjgl:lwjgl:3.3.1", "downloads": {"artifact": {"path": "org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1.jar"}}},
  {"name": "org.lwjgl:lwjgl:3.3.1:natives-windows", "downloads": {"artifact": {"path": "org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1-natives-windows.jar"}}, "rules": [{"action": "allow", "os": {"name": "windows"}}]},
  {"name": "org.lwjgl:lwjgl:3.3.1:natives-windows-arm64", "downloads": {"artifact": {"path": "org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1-natives-windows-arm64.jar"}}, "rules": [{"action": "allow", "os": {"name": "windows"}}]},
  {"name": "org.lwjgl:lwjgl:3.3.1:natives-windows-x86", "downloads": {"artifact": {"path": "org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1-natives-windows-x86.jar"}}, "rules": [{"action": "allow", "os": {"name": "windows"}}]},
  {"name": "org.lwjgl:lwjgl:3.3.1:natives-linux", "downloads": {"artifact": {"path": "org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1-natives-linux.jar"}}, "rules": [{"action": "allow", "os": {"name": "linux"}}]},
  {"name": "com.mojang:text2speech:1.17.9", "downloads": {"artifact": {"path": "com/mojang/text2speech/1.17.9/text2speech-1.17.9.jar"}}, "rules": [{"action": "disallow", "os": {"name": "osx"}}]}
 ]}
json.dump(v1201, open('manifestos/1.20.1.json', 'w'), indent=1)
fm = {"id": "1.20.1-forge-47.2.0", "inheritsFrom": "1.20.1", "type": "release", "mainClass": "cpw.mods.bootstraplauncher.BootstrapLauncher",
 "arguments": {"game": ["--launchTarget", "forgeclient", "--fml.forgeVersion", "47.2.0", "--fml.mcVersion", "1.20.1"],
  "jvm": ["-Djava.net.preferIPv6Addresses=system", "-DignoreList=bootstraplauncher,securejarhandler,${version_name}.jar", "-DlibraryDirectory=${library_directory}", "-p", "${library_directory}/cpw/mods/bootstraplauncher/1.1.2/bootstraplauncher-1.1.2.jar${classpath_separator}${library_directory}/cpw/mods/securejarhandler/2.1.10/securejarhandler-2.1.10.jar"]},
 "libraries": []}
json.dump(fm, open('manifestos/1.20.1-forge-47.2.0.json', 'w'), indent=1)
D = {"descricao": "Forge 1.20.1 (manifesto de versão na distribuição), conta offline, perfil, tela cheia, conectar ao entrar (quickPlay), regra de versão do Windows, VAC sem as flags do Java 25.",
 "servidor": {"id": "moderno-1.20.1", "name": "Moderno", "description": "teste", "icon": "", "version": "1.0.0", "address": "moderno.exemplo.invalid", "minecraftVersion": "1.20.1", "mainServer": False, "autoconnect": True,
  "javaOptions": {"suggestedMajor": 17, "supported": ">=17.x"},
  "modules": [
   mod("ForgeHosted", "net.minecraftforge:forge:1.20.1-47.2.0:universal", subs=[
     {"id": "1.20.1-forge-47.2.0", "name": "Manifesto", "type": "VersionManifest", "artifact": art()},
     mod("Library", "cpw.mods:securejarhandler:2.1.10")]),
   mod("ForgeMod", "com.exemplo:moderno:1.0"),
   mod("ForgeMod", "com.exemplo:padrao-ligado:1.0", req={"value": False}),
   mod("ForgeMod", "com.exemplo:desligado-na-config:1.0", req={"value": False}),
   mod("ForgeMod", "com.exemplo:com-classificador:1.0:client@zip")
  ]},
 "manifestos": {"common/versions/1.20.1/1.20.1.json": "1.20.1.json", "common/versions/1.20.1-forge-47.2.0/1.20.1-forge-47.2.0.json": "1.20.1-forge-47.2.0.json"},
 "modelos": {"nativos": {"META-INF/MANIFEST.MF": "m", "{jar}.dll": "d {jar}", "windows/x64/{jar}-sub.dll": "s", "{jar}.dll.sha1": "h", "pasta/": ""}},
 "zips": {"common/libraries/org/lwjgl/lwjgl/3.3.1/lwjgl-3.3.1-natives-windows.jar": "nativos"},
 "arquivos": {"instances/.perfis/a1b2c3d4/moderno-1.20.1/sentinel": "x"},
 "conta": {"type": "offline", "displayName": " Offline ", "username": "Offline", "uuid": " 00000000-0000-0000-0000-000000000002 ", "accessToken": "anything_here"},
 "perfil": "a1b2c3d4",
 "config": {"maxRAM": "8G", "autoConnect": True, "game": {"resWidth": 1280, "resHeight": 720, "fullscreen": True}, "mods": {"com.exemplo:desligado-na-config": {"value": False}}},
 "vac": True, "launcherVersion": "6.0.0"}
json.dump(D, open('casos/forge-1.20.1.json', 'w', encoding='utf8'), indent=1, ensure_ascii=False)
print('ok')
