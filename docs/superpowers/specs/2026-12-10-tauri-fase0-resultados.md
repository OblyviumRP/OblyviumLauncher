# Tauri · Fase 0: resultados (rascunho)

Data: 2026-12-10. Plano: `../plans/2026-12-09-tauri-fase0.md`. Em andamento: só o Windows foi medido.

## Respostas do Erick
- Alvos: os dois Macs (Intel e Apple Silicon) e as distribuições Linux mais usadas (2026-12-09).
- Máquinas de teste Mac/Linux: pendente.
- Lançamentos com VAC (de onde sai o `npm run dist`): pendente.

## Ferramentas
- Rust 1.100.1 (stable-msvc), tauri-cli 2.13.0, VS 2022 Build Tools (C++).

## VAC
- `cargo test -p launcher-core` em debug e release: 2 de unidade + 3 de paridade passam (`provar` = HMAC-SHA256
  com a chave gerada; `abrir` devolve agente e mod com o `vac` esperado; cifra e tag adulteradas recusadas).
- Chave em claro no binário de release (`vac_parity-*.exe`): nenhuma.
- O MSVC compilou o `cripto.c` sem ajuste.

## fps no Início
| Webview | Máquina | Parado | Ponteiro | Maximizado |
|---|---|---|---|---|
| Chromium (referência) | … | … | … | … |
| WebView2 (build de debug, interface de produção) | PC do Erick, monitor de 144 Hz | 144 (pior 80) | 144 (pior 137) | 144 |
| WKWebView | … | … | … | … |
| WebKitGTK | … | … | … | … |

## Tamanho e memória (Windows)
| | 5.4.2 (Electron) | Fase 0 (Tauri) |
|---|---|---|
| Instalador | 94,3 MB | 2,6 MB (NSIS; WebView2 baixado pelo bootstrapper quando falta) |
| Executável | 210,8 MB | 9,5 MB |
| Instalado | 342,7 MB | … |
| Memória no Início (20 s após abrir, árvore de processos) | 470 MB working set, 370 MB privada, 4 processos | 471 MB working set, 276 MB privada, 7 processos (build de release; o WebView2 compartilha DLLs do Edge, por isso o working set não cai) |

## Downloads
- CDN (`launcher.oblyvium.com.br`): responde `206` com `Content-Range` nos módulos da distribuição e no
  `conteudo/` (retomada possível); só HTTP/1.1 (sem HTTP/2); 68,5 MB/s num jar de 20,3 MB a partir desta máquina.
- `helios-core` 2.3: fila de 15 downloads simultâneos (`fastq`); cada tentativa recomeça o arquivo do zero
  (até 10 tentativas, só em timeout, 1 s entre elas); o hash é conferido depois, relendo o arquivo
  (MD5 nos módulos da distribuição, SHA-1 nos da Mojang).
- `core/conteudo.js` da 5.4.2: 12 simultâneos.
- Instalação limpa, Jogar com tudo instalado, queda de conexão: pendentes (conta de medida).

## Portão
| Critério | Resultado |
|---|---|
| Início fluido no WebView2 | passou: 144 fps a 144 Hz parado, com ponteiro e maximizado (sem referência Chromium: no teto do monitor não há o que comparar) |
| Idem no WKWebView e no WebKitGTK | pendente (máquinas) |
| `provar` e `abrir` idênticos, sem chave em claro | passou |
| Perguntas da seção 6 da spec respondidas | pendente |

## Fase 1 (casca e contrato) — 2026-12-10
- 11 commits (670d36d..6029d31), cada tarefa revisada antes da seguinte; `cargo test --workspace`: 34 passam;
  clippy limpo; `npm --prefix ui run build` limpo.
- Roteiro na janela (`npx tauri dev`, `OBLYVIUM_CONFIG_DIR` em %TEMP%), feito pelo Erick no Windows: tudo ok —
  janela sem moldura, arrastar, maximizar, botões, todas as telas, configurações persistem ao reabrir,
  reabre maximizado, instância única, bandeja (esconder, voltar, Sair), abrir pasta de dados.
- Mudanças em relação ao plano: chaves `*GB` com `rename` explícito (o camelCase gerava `maxRamGb`);
  `load(..., move_legacy)` — até a Fase 7 o launcher em Tauri não leva a config antiga da 5.x; menu da
  bandeja registrado uma vez; comandos assíncronos; gravação num clone antes de trocar o estado.
- Não testado: bandeja no macOS/Linux e o clique no Dock (`RunEvent::Reopen`), por falta de máquina.
- Pasta de dados (decidido pelo Erick em 2026-12-10): o launcher em Tauri usa a mesma pasta da 5.x
  (`.OblyviumLauncher`). Até a Fase 3 (download com hash conferido arquivo a arquivo) ele só lê dessa pasta;
  gravar nela começa na Fase 3.

## Fase 2a (distribuição, servidores, perfis e mods)

- `cargo test --workspace`: 83 passaram (79 no launcher-core); clippy sem avisos; build da interface sem erro.
- Conferência na janela (2026-12-10): o jogador conferiu a lista da Task 10 e respondeu "está tudo certo". A distribuição de verdade foi baixada (`distribution.json` de 65 548 bytes na pasta temporária) e o servidor escolhido ficou gravado na config.
- Pasta de dados: 22 568 arquivos, última alteração 07/12/2026 19:23:03, igual antes e depois.
- Revisões: cada task passou por revisão contra a 5.x. Correções que saíram delas: Java por plataforma igual ao helios, cena do card com emoji, fsync da cópia da distribuição, e na interface fila única de comandos, volta ao último estado confirmado quando um comando falha, propagação do `available` dos mods filhos e cópia nova da lista ao renomear perfil.
- Ficou para a Fase 3: migração de pastas de servidor com versão no id; lixeira da pasta do perfil excluído.
- Ficou para a Fase 4: travas "Jogo aberto" ao trocar e excluir perfil.
- Pendências pequenas: falha de comando só vai para o console (a 5.x mostrava aviso), porque o contrato não tem evento de mudança; `..` no caminho do Java não é resolvido no Mac/Linux.

## Fase 2b (contas)

- `cargo test --workspace`: 110 passaram; clippy sem avisos; build da interface sem erro.
- Conferência na janela (2026-12-10): o Erick passou pelos 7 itens da Task 7 e respondeu "Tudo certo" — primeira abertura sem conta, login Microsoft (janela fecha sozinha, nome do Minecraft aparece), fechar o login no meio sem efeito, conta offline com "Nome inválido" para nome com espaço, troca de conta persiste ao reabrir, logout Microsoft (janela fecha em ~5 s, conta sai, novo login mostra o seletor de contas), logout offline sem janela.
- Pasta de dados: 22 568 itens (21 022 arquivos), última alteração 07/12/2026 19:23:03, igual antes e depois. A pasta temporária com os tokens foi apagada depois da conferência.
- Correções que saíram das revisões: duplo clique no login/logout devolve "já aberto" em vez de erro; login e logout esperam a fila de comandos antes de trocar a lista; troca de conta que falha volta ao último estado confirmado pelo Rust.
- Ficou para a fase das skins: token do Minecraft para trocar skin (`mcToken`).
- Contas Mojang (legado): continuam na lista, valem sem checar e saem sem chamar a Mojang.

## Fase 2c (status, notícias, notificações, changelog)

- `cargo test --workspace`: 158 passaram (153 no launcher-core); testes de rede (`--ignored`): 2 passaram — feeds de verdade sem descartes e status de `jogar.oblyvium.com.br` pelo SRV (porta 25572); clippy sem avisos; build da interface sem erro.
- Conferência na janela (2026-12-10), feita pelo Erick: card do servidor com 0 de 500 jogadores e 141 ms; notícias com "Não foi possível carregar as notícias agora." (o `rss` da distribuição é texto de exemplo); sino sem erro; changelog vazio para a 0.1.0 como na 5.x; botões do repositório e de issues abrem no navegador. Achado: o Jogar ainda caía no mock e dizia "Entre em uma conta" com conta logada — agora avisa que abrir o jogo ainda não está na versão de teste (a6561de), até a Fase 4.
- Pasta de dados: 22 568 itens, última alteração 07/12/2026 19:23:03, igual antes e depois. A pasta temporária foi apagada.
- Correções que saíram das revisões: prazo total de 15 s no status do servidor; data de notícia com zona "UTC" e com dia da semana errado; sem `If-None-Match` vazio; lista de notificações vistas gravada na mesma trava do poll (sem perder id) e sem repetidos; marcar como vista fora da fila de comandos.
- Diferenças da 5.x: datas do RSS só em RFC 2822/ISO; o ping limita o pacote a 1 MiB em vez de 5 leituras; quem espera uma leitura do changelog que falhou tenta de novo.

## Fase 3a (motor de download e arquivos da Mojang)

Feita em 2026-12-10, commits ebc4feb..0665ea0 (local, sem push). 184 testes no launcher-core, clippy limpo.

- **Instalação limpa do 26.3 numa pasta de teste** (`%TEMP%\oblyvium-fase3a`, apagada depois): 5225 arquivos, 617,2 MB em 41,5 s (14,9 MB/s).
- **Segunda passada (cache, como Jogar):** 5225 arquivos conferidos em 88 ms, nada a baixar.
- **Terceira passada (`--full`, como Verificar arquivos):** todos os hashes refeitos em 250 ms, nada a baixar.
- **Bibliotecas:** a regra do helios (`isLibraryCompatible` + natives) rodada em node sobre o mesmo JSON escolhe as mesmas 74 bibliotecas que o Rust; diff vazio.
- **Comparação com a `.OblyviumLauncher\common` real (só leitura, sha256):** 5192 iguais; 2 diferentes (`versions/26.3/26.3.json` e `assets/indexes/34.json`); 33 "faltando na 5.x".
  - As diferenças vêm da Mojang, não do código: ela publicou um JSON novo do 26.3 em 2026-12-10 06:59 UTC com outro índice de assets (sha1 4ae5e74d…, antes 1180e516…), que troca o hash de 33 traduções (`minecraft/lang/*.json`). A 5.x abriu às 09:26 com o índice antigo; o Rust baixou o novo e conferiu o sha1. Os 33 "faltando" são essas traduções novas, que a 5.x baixa no próximo Jogar em que ela pegar o JSON novo.
- **Pasta de dados:** 22962 itens, última mudança 10/12/2026 09:51:16 antes e depois do teste. A contagem subiu desde a 2c (22568) porque o 5.x e o jogo ficaram abertos hoje (logs, instância do usuário, JSONs que a 5.x regrava); nada disso veio do código novo.
- **Ajustes das revisões:** nomes reservados do Windows ignorados no `safe_join`; data do cache em ns; temporário do cache por processo; troca do `.part` tenta de novo quando o jogo segura o arquivo; `.part` completo e certo só é renomeado; URL inválida falha sem retentar; progresso fora do lock; resposta 206 com faixa errada recomeça; mensagens do JSON da versão mais claras.
- **Sem teste automático:** troca com o arquivo preso pelo Windows e 206 com faixa errada.
- **Para depois:** 5xx/429 da CDN ainda param a instalação (igual à 5.x); cancelar pode levar até 30 s com a conexão parada; o exemplo refaz o hash dos baixados para encher o cache (alguns segundos na primeira instalação); em 3b, hash vazio no índice da distribuição vira "sem hash".

## Fase 3b (pack da distribuição, configurações do jogador e conteúdo)

Commits: f09b11a, af1fb8b, 1a5e9a0 (pasta do jogo, configurações, pack), f8a6c13, 3eda4a8 (formatos, assinatura, rede e loja), 2fdb405 (`prepare::run` e `examples/pack.rs`), be358ba e 856e0be (ajustes das duas revisões, ambas APROVADAS). `cargo test --workspace`: 215 no launcher-core (+1, 3, 1), 2 ignorados; clippy `-D warnings` limpo.

Revisões:
- Tasks 1–3: a distribuição real (3 servidores) passada pelo helios-core e pelo Rust deu as mesmas 197 linhas (url, caminho, MD5, tamanho); nenhum módulo de fora. Configurações do jogador por servidor (15/23/23) iguais ao `isPlayerSetting`.
- Tasks 4–6: paridade linha a linha com `conteudo.js`; assinatura Ed25519 sem prehash, base64 tolerante não deixa assinatura ruim passar, hash validado antes de virar caminho ou URL.
- Ajustes: mods por link e ordem sem maiúsculas; cancelar antes de desligar mods e antes do conteúdo; cache salvo mesmo com erro; pedido pequeno cancelável no meio; BOM e espaços na assinatura como no Node; exemplo recusa também `Oblyvium Launcher`; checagem de `Send` em tempo de compilação; testes de repetição (503 = 3 pedidos, 404 = 1) e de manifesto local com assinatura errada.

Instalação limpa do `oblyviumvulkan` numa pasta de teste (`%TEMP%\oblyvium-fase3b`), 10/12 ~10:45, com a 5.x e o jogo abertos:
- 1ª passada: 5283 conferidos (58 do pack, igual à contagem de módulos com `artifact.url` na distribuição), 5283 baixados, 685,8 MB em 45,4 s (Mojang + pack + rede + loja); `rede: Some(true); loja: Some(true)`.
- 2ª passada (cache): 0 baixados, 0,8 s, sem status "Baixando…".
- 3ª passada (`--full`, Verificar arquivos): 0 baixados, 0,4 s, conteúdo não roda (`None`).

Comparação sha256 com a `.OblyviumLauncher` (só leitura):
- `common/`: 5225 iguais; diferentes só `versions/26.3/26.3.json` e `assets/indexes/34.json`, e 33 objetos "falta na 5.x" — a mesma atualização da Mojang de 10/12 explicada na 3a.
- `instances/oblyviumvulkan/`: 7855 iguais, incluindo `oblyvium/` inteiro (7796 arquivos da loja, 40 manifestos e `.sig`, `em-uso.txt` com 20 manifestos, `principal.zip`, `cobre.txt`) e `.versao-minecraft`. Diferenças só nas 10 configurações do jogador (`options.txt`, `servers.dat`, configs de sodium, modmenu, voxy, NoChatReports, voicechat): as da pasta real são do Erick, as da pasta de teste são as do pack.
- Nenhum `.part` sobrando.

Configurações do jogador, arquivo estragado e troca de versão (mesma pasta, um Jogar depois de mexer):
- `options.txt` com linha a mais e `sodium-options.json` = `{"teste":true}`: mantidos.
- `modmenu.json` zerado, `servers.dat` apagado, jar do lithium com 1 byte a mais, 1 arquivo da loja apagado: voltaram (3 baixados do pack, 0,9 MB, mais o da loja).
- `mods/teste.jar` com `.versao-minecraft` = 26.2: virou `teste.jar.disabled`, `.versao-minecraft` = 26.3.
- Conferência depois: igual à anterior, mais só o `teste.jar.disabled` do próprio teste.

Pasta de dados: 22962 itens, última gravação 09:51:16 antes e depois (nada gravado pelo exemplo). Pasta de teste apagada.

Sem teste automático: rename travado pelo Windows no meio do conteúdo; o leitor de `oblyvium/` do jogo (não está em nenhum repositório local; o layout foi mantido igual byte a byte). Fica para depois: verificação em `spawn_blocking` e ligação com o Tauri (depois da conferência da 3c); lista de bloqueio do Modrinth com as telas de mods.

## Fase 3c (Java, migração e lixeira do perfil)

Commits: f65c733, 77fb1e8, c4f26bd, 33c624c (Java: conferir, achar, Adoptium/Corretto, baixar e extrair), e8e83f8 (migração dos ids com versão), 24a4be8 (lixeira do perfil), f53832b (exemplo `java`), 92dae01 e 2d0c23c (ajustes das duas revisões, ambas APROVADAS). `cargo test --workspace`: 248 no launcher-core (+1, 3, 1), 3 ignorados; clippy `-D warnings` limpo. O teste com a lixeira de verdade (`real_trash_round_trip`, ignorado por padrão) passou: a pasta foi para a lixeira e foi tirada de lá.

Revisões:
- Java: código igual ao plano; regex de versão, filtro e ordem iguais ao helios; a API real do Adoptium (78 entradas para o 25) dá `OpenJDK25U-jdk_x64_windows_hotspot_25.0.5.1_2.zip` (~141 MB), cujo primeiro item é `jdk-25.0.5.1+2/`; zip 9 e tar recusam caminho que sai da pasta.
- Migração e lixeira: paridade com `servermigration.js` e `profilemanager.remove`; a mudança de propósito (ids anteriores mantidos quando um falha) confere.
- Ajustes: troca da pasta do JDK com repetição em acesso negado (antivírus logo depois de extrair) e sem apagar a pasta velha antes da nova entrar; `replacen` no `javaw.exe`; desfazer que falha na migração vai no erro com as pastas que não voltaram; versão do id só com dígitos ASCII; exemplos recusam a pasta do launcher pelo caminho absoluto (conferido rodando com `.` de dentro de uma `.OblyviumLauncher` falsa no temp).
- Ficou de lado (menor): faixa de versão com espaço ou `||` não lê no Rust (a distribuição só gera `>=N.x`); candidatos perdedores da migração não são normalizados na config; parte de versão maior que u64.

## Fim da Fase 3 (pasta vazia preparada pelo Rust inteiro)

`%TEMP%\oblyvium-fase3`, 10/12 ~11:30, `pack` e depois `java` duas vezes, com a 5.x e o jogo abertos:
- pack: 5283 conferidos (58 do pack), 685,8 MB em 69,0 s (a rede estava mais lenta que na 3b); rede e loja `Some(true)`.
- java, 1ª: `Missing` → Adoptium → baixou e extraiu `jdk-25.0.5.1+2` em 4,8 s no total; busca depois acha o mesmo; `java.version` 25.0.5.1, Eclipse Adoptium (sondado de verdade). `runtime/x64` só com a pasta do JDK, sem `.zip`, `.extraindo` ou `.velho`.
- java, 2ª: achou sem baixar, 0,7 s.

Comparação sha256 com a `.OblyviumLauncher` (só leitura):
- `common/`: 5258 iguais; diferentes só `versions/26.3/26.3.json` e `assets/indexes/34.json`, que a 5.x regrava com outra formatação (a 3a confere os dois pelo sha1 da Mojang); 0 objetos faltando (a 5.x baixou o índice novo às 11:27, ver abaixo).
- `instances/oblyviumvulkan/`: 7855 iguais; diferenças só nas 10 configurações do jogador.
- `runtime/x64`: a 5.x tem `jdk-25.0.4.1+1` e o Adoptium agora entrega `jdk-25.0.5.1+2`; a lista de arquivos é a mesma (431 = 431, nenhum a mais ou a menos). Conteúdo não comparado (versões diferentes).
- Nenhum `.part`.

Pasta de dados: 22962 itens / 09:51:16 antes; 22997 / 11:28:12 depois. A diferença é do jogador: às 11:27:39 a 5.x abriu o jogo (`javaw`) na instância de modpack `inst-4f3c6f02` (26.2 Forge) e gravou `common/assets/indexes` (2), `common/assets/objects` (64), `common/instancias-meta/26.2-forge-65.1.7.json` e arquivos de `instancias/inst-4f3c6f02`. Nenhum caminho que os exemplos gravam (só `%TEMP%`). Pastas de teste apagadas.

Conclusão: a pasta vazia preparada pelo Rust (3a + 3b + 3c) bate com a da 5.x hash a hash, menos as configurações do jogador, a formatação dos 2 JSONs da Mojang e a versão do JDK que o Adoptium publicou depois.

O que liga no app na fase seguinte:
- migração (`Config::migrate_versioned_ids`) no carregamento e no `distro::sync`, gravando a config quando `moved` não vem vazio;
- Jogar = `prepare::run` + `java::find` (`Other` → gravar o executável; `Missing` → perguntar e `java::install::install`) + gravar a config;
- apagar perfil = `instance::remove_profile` com `move_to_trash` + gravar a config;
- `spawn_blocking` na verificação, na sondagem do Java e na extração; progresso do download do Java na interface.

## Fase 4a

Plano: `docs/superpowers/plans/2026-12-10-tauri-fase4a.md` (0d31e25, com os casos dourados). Commits: 468215d (ids Maven), 76198f5 (mods), ad4c613 (carregador), e570bb5 (classpath, nativos, argumentos, VAC e `build`; as Tasks 4 e 5 foram juntas porque a 4 sozinha deixava código sem uso), 23a568f (teste dourado), 9429bd0 (correções da revisão).

Resultado:
- `launch::build` dá o mesmo comando que o `ProcessBuilder` da 5.x nos quatro casos (`fabric-26.3-microsoft`, `fabric-26.3-offline-perfil`, `forge-1.7.10`, `forge-1.20.1`): programa, pasta, argumentos um a um, nativos extraídos, listas de mods, JSON gravado e `sentinel` apagado.
- O teste pega diferença: com `launcher_name` trocado de propósito ele falha no argumento 9 do primeiro caso.
- `gerar.cjs` rodado de novo depois da implementação: `esperado/` não mudou.
- 274 testes do core passando (3 ignorados), clippy limpo.
- Revisão independente contra `processbuilder.js`, `vac.js` e o helios: nada crítico nem importante. Corrigidos: nome do VAC sem aleatório vira erro (antes o mod sobrescreveria o agente), config de mod em lista liga o mod como no JS, entrada de nativo que não abre é pulada, `Number()` não aceita `inf`/`nan`, teste do macOS confere o separador de verdade.
- Ficaram como estão (anotados): `extract: {}` sem `exclude` extrai tudo (a 5.x quebra); `mc_version_at_least`/`parse_int` repetidos em `distro/java.rs`; `required.value` não booleano (`0`) vale obrigatório no Rust e opcional no JS (código da Fase 2).

Não coberto: o dourado só roda no Windows; macOS tem só o teste de formato e Linux nenhum. Comportamento com `sentinel` sendo junção do Windows e nomes não UTF-8 dentro dos jars não foi conferido.

Para a 4b:
- abrir o processo com `blocked_env` fora do ambiente, `cwd` do comando, desanexado;
- os caminhos passados ao `build` (pasta do jogo, `common`, nativos) têm que estar com o separador do sistema, senão os argumentos saem diferentes da 5.x;
- log com o token escondido, detectar que o jogo abriu, parar;
- apagar a pasta dos nativos quando o jogo fecha;
- `vac::unpack` com o `vac.bin` dos recursos do app; ticket do VAC; aviso de memória; checagem de Vulkan.

## Fase 4b

Plano: `docs/superpowers/plans/2026-12-10-tauri-fase4b.md` (0ea3fc9). Commits: 686efa5 (ticket sem rede), 196a4fc (pedido do ticket e reserva), ebfee97 (memória), 5b4371a (Vulkan), 8d18e26 (processo do jogo), b35dfff (correções da revisão).

Resultado:
- `launch::ticket`: prova, motivo da falha, reserva e `obtain` (site fora do ar ou 5xx usa a reserva; outra falha recusa, menos em desenvolvimento). Testado contra servidor local, nunca o site.
- `launch::game`: abre desanexado, sem `JAVA_TOOL_OPTIONS`/`_JAVA_OPTIONS`/`JDK_JAVA_OPTIONS`, ticket no stdin que fecha logo depois, log em linhas inteiras, eventos `Detected`/`Started`/`Joining`/`Joined`/`Exit`, parar, nativos apagados e relatório de queda no fim. Testado com um jogo falso (.bat); o teste falha se o stdin não fechar (conferido tirando o fechamento de propósito).
- `launch::memory`: nesta máquina a paginação lida pelo Rust é a mesma que o `pageFilesFrom` da 5.x dá com a saída do mesmo PowerShell (29696 MB alocados, gerenciada, mesmo disco).
- `launch::vulkan`: nesta máquina, mesma resposta que o `vulkan.js` da 5.x (sem problema). Trocando o nome da extensão de propósito o Rust passa a dizer `NoSupport`: a lista do driver é lida de verdade.
- 300 testes do core passando (5 ignorados, rodados à mão os de memória e Vulkan), clippy limpo.
- Revisão independente: nada crítico. Corrigido o importante (`stop` no Unix podia mandar `SIGTERM` para um pid já liberado; agora confere e mata com a trava do processo) e os menores baratos (ordem dos eventos entre stdout e stderr, `id` do desafio só em texto, saída do PowerShell sem UTF-8, teste do stdin fechado).

Ficaram como estão: conta sem `displayName` manda `"nick":""` (a 5.x omitia; o site recusa os dois); `exp` em texto não vale na reserva (a 5.x convertia); tirar as variáveis da JVM do ambiente não tem teste próprio (mexer no ambiente do processo de teste afetaria outros testes); o teste do commit livre só confere que é maior que zero.

Achado no caminho: no Windows, com `DETACHED_PROCESS`, um programa de console aberto pelo `cmd` (`more`, `findstr`) espera um console e trava. O Java é aberto direto pelo launcher com os pipes, então isso não afeta o jogo; afetou só o jogo falso dos testes, que usa comandos internos do `cmd`.

Não coberto: o código só de Unix não foi compilado (lido na revisão); nada rodou com o Java e o Minecraft de verdade; Vulkan ausente ou sem suporte só pelo teste de mutação.

Para a 4c:
- ordem do Jogar: Java → `prepare::run` → sessão Microsoft → `ticket::obtain` (com `vac::available().then_some(&vac::prove)`, `ticket::url()`, `vac-ticket.json` na pasta do launcher; `LAUNCHER_DESATUALIZADO` dispara a atualização) → `build` com a pasta dos nativos (`<temp>/WCNatives/<32 hex>`) e `vac::unpack` com o `vac.bin` dos recursos → `game::spawn` com `ticket::stdin`;
- `game::loggable` no log dos argumentos; `started_at` marcado antes do `build`;
- `Detected` esconde ou minimiza conforme `launcherOnPlay`; `Exit` mostra a janela de volta; `Started`/`Joining`/`Joined` no Discord;
- `memory::warning(ram_mb(maxRAM do perfil))` e `vulkan::problem()` só quando `applies`: os dois bloqueiam (PowerShell até 10 s, carregar o driver), então `spawn_blocking`;
- decidir se a sonda do Vulkan roda num processo à parte (um driver com defeito derruba quem roda a sonda).

## Fase 4c

Plano: `docs/superpowers/plans/2026-12-10-tauri-fase4c.md` (b7e4245). Commits: 868c889 (pasta dos nativos e `vac.bin` embutido), 69c3e57 (Discord), 9bb3f09 (Jogar/Verificar/Parar/memória/Vulkan no app, pasta de dados isolada), b2c3ede (interface), b1ade75 (correções da revisão).

Resultado:
- O launcher em Tauri entrou no servidor de verdade (2026-12-10, com a conta offline `teste123` e depois com a conta Microsoft do Erick): ticket emitido pelo site com a chave da 6.0.0, VAC 26.3-0.9 carregado, Erick andou e jogou normalmente. Janela escondida ao abrir o jogo e de volta ao fechar, status no Discord, Parar no jogo e na preparação, e a pasta `WCNatives` apagada no fim: tudo conferido por ele.
- A versão de teste se apresenta como 6.0.0. A chave dela foi registrada no site pelo Erick com o `registerReleaseKey` de sempre (a chave de publicação não passou por mim).
- A pasta de dados fica em `%APPDATA%\Oblyvium Launcher Tauri\.OblyviumLauncher`. Nenhum arquivo das pastas da 5.x foi mexido pelo teste: os que mudaram ali vieram do jogo e do launcher 5.x abertos ao mesmo tempo.
- Linha de comando igual à da 5.x aberta ao mesmo tempo (mesmas 61 entradas do classpath, na mesma ordem, mesmo agente), menos a versão e a memória do perfil.
- 317 testes passando (5 ignorados), clippy limpo.
- Revisão independente antes do teste no servidor: nada crítico. Corrigidos os três importantes (Parar logo antes de abrir ainda abria o jogo; Discord não mudava ao trocar de servidor nem ao desligar o status; a Verificação completa travava o runtime, sem progresso e sem Parar) e o `launcherOnPlay` lido na hora em que o jogo abre.

Achados no caminho:
- O `vac-native` ainda tinha o pacote de teste da Fase 0 (jars de mentira): o Java recusava o agente. Refeito para a 6.0.0 com o agente e o `vac-mod-26.3-0.9` compilados do `origin/main` do VacOblyvium (o checkout local estava no 0.6), e a chave registrada de novo. Quem gerar o `vac-native` daqui em diante precisa usar os jars de verdade.
- Rodar o launcher de dentro do app do Claude (inclusive o terminal do app) quebra o jogo: o Windows redireciona o `%APPDATA%` do pacote para `…\Packages\Claude_…\LocalCache\Roaming`, o classpath diz `Roaming` e o Java abre o caminho redirecionado; o Fabric carrega o Mixin duas vezes (`cannot be cast to IMixinConfigPlugin`/`PreLaunchEntrypoint`). Provado rodando o mesmo comando com o caminho real: o erro some. Não afeta o jogador; o teste precisa rodar num PowerShell aberto pelo Win+R.
- O `cargo tauri` não existe aqui: o CLI vem do npm (`npx tauri dev`).

Desvios do plano: `.map(drop)` no `ensure_java` para um aviso de guard sem uso; a revisão rodou antes do teste no servidor (de propósito, para as correções entrarem antes); a conferência com cancelamento e progresso (`verify::invalid_until`) entrou no core; alguns passos de "teste falhando" só conferiram o erro de compilação.

Ficaram como estão (menores da revisão): título de erro do conteúdo antes de qualquer status; "Carregando informações do servidor.." duas vezes; falha ao abrir o processo mostra um diálogo em vez do fim com -1; sem `onDistro` nem mapeamento do `t()`; Parar durante a busca do Java ainda pergunta; Jogar fica preso se a página recarregar com a pergunta do Java aberta ou se algo entrar em pânico; recusar o download do Java conta como "não"; leitura do Discord sem tempo-limite e sem PONG; `Started` pode chegar depois do `Exit` (como na 5.x).

Não coberto: Linux e macOS.

## Fase 5a

Plano: `docs/superpowers/plans/2026-12-10-tauri-fase5a.md` (d0f5a36). Commits: 7ae95ee (arquivos do perfil), 523f117 (Modrinth), ef2b6a9 (CurseForge pelo site), 0b36650 (instalar, atualizar, reconhecer), 3e79690 (lista de bloqueio no Jogar e no Verificar), 3c5d195 (`.oblyvium`), 84c1706 (aba de conteúdo, capturas, log, pastas), 8e0e28e (Descobrir, instalar e `.oblyvium` na casca), 5a4d348 (interface e texto rico), 343c9cf (correções da revisão), 475c894 (duas diferenças da 5.x pedidas pelo Erick), 16811f5 (achado do teste).

Testes: 401 no core (5 ignorados), 15 na casca, 5 do `vitest` (texto rico). Clippy limpo com `-D warnings`. Nenhum teste fala com a Modrinth, o CurseForge ou o site de verdade.

Teste no app (2026-12-11, launcher aberto pelo Erick num PowerShell do Win+R, saída em `target/fase5a-teste.log`):
- Descobrir: busca nas abas Modrinth e CurseForge, página do projeto (descrição formatada, galeria, versão compatível), link da descrição abre no navegador sem tirar o launcher da página, instalação pela Modrinth (Iris) e pelo CurseForge (Sodium Extra, pelo site, sem chave no launcher). As dependências do Sodium Extra já estavam no modpack e foram puladas, como na 5.x: o download de uma dependência ficou só nos testes automáticos, assim como o "já está instalado" (o botão já mostra instalado).
- Aba de conteúdo: título, ícone e versão; ligar e desligar; resource pack ligado; remover para a Lixeira; atualizar; "Adicionar arquivos". Tudo ok.
- Capturas e log depois de jogar: a captura (F2) aparece, o log mostra o fim do `latest.log`, "Abrir pasta" abre `screenshots`. Com o jogo aberto, instalar recusa com "Jogo aberto".
- `.oblyvium`: exportado (`OblyviumVulkan-adicoes.oblyvium`, 34 entradas, índice `oblyvium-adicoes.json` no formato da 5.x; Photon como link com sha1, Excalibur embutido) e importado arrastando para a janela em outro perfil. Sem `.oblyvium` da 5.x para conferir a importação dele.
- Lista de bloqueio: não conferida no app, a distribuição não bloqueia nada nos três servidores. Coberta pelos testes automáticos (inclusive o `.disabled` no caminho).
- Pastas da 5.x: datas iguais antes e depois, conferidas pelo Erick fora do app do Claude.

Achado no teste: um mod instalado e depois removido continuava "instalado" na Descobrir. A marca de "instalado nesta sessão" da interface nunca era apagada (o `ui/src/lib/install.ts` é o mesmo da 5.x, que tem o mesmo defeito). Corrigido em 16811f5 e conferido pelo Erick.

Revisão independente (duas, em paralelo: segurança do Rust e fidelidade à 5.x). Corrigido:
- a busca falhava sem a lista do modpack; a 5.x segue sem ela;
- arquivo preso pelo jogo no Windows (erros 32 e 33) dava "não foi possível falar com o Modrinth", não "o arquivo está em uso pelo jogo" (provado com um teste que prende o arquivo como o Java);
- mensagens com o nome do projeto não eram traduzidas: agora vão como modelo + `vars`, como o `t(..., { title })` da 5.x;
- `.part` que ficava quando o rename final falhava; comentário errado no CurseForge.

Diferenças da 5.x pedidas pelo Erick (475c894):
- um `<mod>.disabled` no caminho não segura mais um mod proibido ligado: vai para a Lixeira e o mod é desligado (a 5.x desistia e o jogo abria com ele);
- atualizar, instalar e importar seguram o "ocupado" do Jogar: recusam com o jogo aberto e o Jogar não começa no meio (a 5.x só conferia no começo da importação);
- se o jar velho estiver preso, a atualização tira o novo, para não ficarem as duas versões.

Diferenças que ficaram: os nomes de arquivo são conferidos com mais rigor que na 5.x (`com1.jar`, `:` e ponto ou espaço no fim são recusados no `.oblyvium` e nas ações da aba de conteúdo; o Windows nem cria esses nomes); a lista de capturas pula o arquivo que não dá para ler, em vez de voltar vazia.

Ficaram como estão (menores da revisão): sem CSP no `tauri.conf.json` (vem das fases anteriores; a única defesa do texto rico é o DOMPurify); a importação lê cada arquivo embutido inteiro na memória; links do `.oblyvium` sem sha1 não são conferidos por hash (a exportação sempre grava); dois arquivos com o mesmo nome no mesmo plano de instalação se sobrescrevem; o `Retry-After` da Modrinth não tem teto; a lista do modpack incompleta não fica no cache; `compatibleVersion.date` vazio vira `null`.

Para depois: instâncias, `.mrpack` e o `installed` dos modpacks (5b); skins e relatórios de falha (5c).

## Fase 5b1

Plano: `docs/superpowers/plans/2026-12-11-tauri-fase5b1.md` (f0baed2). A 5b foi dividida em 5b1 (só o core: guardar os modpacks, meta da Modrinth, instalar com os processadores do Forge, argumentos, dourado contra a 5.x) e 5b2 (abrir o jogo, `.mrpack`, comandos do Tauri, interface, modpack escolhido no `config.json` no lugar do `localStorage`, teste no app). Commits: 332f5ce (esperado dourado gerado pela 5.x), 784d707 (guardar), 2a7ec9b (meta), bddf93c (regras e lista de arquivos), ebb36a4 (instalar e processadores), 12e04f7 (argumentos e nativos), e1b459a (dourado), a0a2dd4 (correções da revisão).

Testes: 438 no core (5 ignorados), 15 na casca. Clippy limpo com `-D warnings`. Nenhum teste fala com a Modrinth ou a Mojang: a meta vem de cópias cortadas em `tests/golden/meta`.

Dourado: o `gerar-instancias.cjs` roda o `instalador.js` e o `metamodrinth.js` da 5.x sem rede (o `got`, o `baixador.js` e o `spawn` trocados por falsos) em 5 casos: vanilla 1.20.1 com conta Microsoft, Fabric 26.3 offline em tela cheia, Forge 1.20.1 (6 processadores), Forge 1.7.10 (assets `virtual`) e 1.5.2 (`map_to_resources`). O Rust dá o mesmo JSON da versão, a mesma lista de arquivos, os mesmos processadores e textos de andamento, os mesmos assets antigos, os mesmos argumentos e os mesmos nativos nos 5. Passou na primeira vez.

Defeitos da 5.x mantidos de propósito (o dourado prova): nos argumentos do jogador as aspas só juntam quando abrem o argumento (`-Dteste="a b"` vira dois argumentos); no Windows x64 os jars de nativos arm64 e x86 também são extraídos. Ficam para o Erick decidir na 5b2.

Desvios conscientes (lista completa no plano): só `https://launcher-meta.modrinth.com/` na meta; caminhos do JSON pelo `safe_join`; cópia offline só com nome de um componente; arquivos conferidos por hash; ícone com `:` recusado; nome cortado sem partir caractere; processadores sem janela; pasta ligada copiada pelo conteúdo (o fs-extra copiava o link).

Revisão independente. Corrigido em a0a2dd4: a conferência não mostrava progresso (a 5.x avisava a cada 50 arquivos); arquivo sem endereço não era pulado nem caminho repetido juntado; manifesto sem a lista não caía na cópia offline; a meta só repetia em erro de conexão ou tempo (o `got` repetia qualquer erro de rede); `mavenPath` com parte ausente; pasta ligada fazia o Duplicar falhar; RAM `1e400` virava `u64::MAX` em vez de nula.

Ficaram (menores): `javaVersion.majorVersion` negativo vira 8 (a 5.x mantinha o negativo); número com fração no nome da biblioteca (`1.0` vira "1.0", a 5.x escrevia "1"); `null` no nome da biblioteca escreve "undefined" (a 5.x escrevia "null" só na chave de juntar). Para a 5b2: um só `Meta` no estado do Tauri (o cache é dele), `build_args` dentro de `blocking`, o `resolve` não tem cancelar (até ~63 s sem rede, como na 5.x), e quem chama aplica os padrões de RAM, largura e altura da 5.x.

Não testado no app: nada da 5b1 aparece na interface ainda.

## Fase 5b2

Plano: `docs/superpowers/plans/2026-12-11-tauri-fase5b2.md` (5e8129c). Commits: 70f2d69 e 0a9bfa6 (modpack escolhido no `config.json` e `instances` na visão), 692e23c (`.mrpack`: ler, importar, exportar), e7bb76c (instalar da Modrinth), d87e3dd (log do jogo do modpack), 1c892d5 (comandos do Tauri), be30562 (`:` no nome de mundo), 7fcdb2e (abrir o jogo do modpack), 6484327 (interface no Rust), af34999 (aspas e nativos), d8dd97e e cec841e (importar sem travar e com andamento), 7db2009 (correção da revisão).

Testes: 454 no core (5 ignorados), 21 na casca, 5 na interface. Clippy limpo com `-D warnings`. Nenhum teste fala com a Modrinth: servidores de teste próprios.

Teste no app (Erick, 2026-12-11): passou tudo. Fabric com imagem até o menu, Forge 1.20.1 com "Instalando o Forge (n/6)", modpack da Modrinth pelo Descobrir, exportar e importar de novo, mods dentro do modpack, mundos, arquivos, duplicar, trocar versão, apagar (recusado com o jogo aberto), modpack escolhido continua depois de reiniciar. O importar parecia travado com o COBBLEVERSE (697 MB para baixar): agora roda fora da fila e o botão mostra o passo e a porcentagem.

Diferenças da 5.x pedidas pelo Erick: só `https` e os sites da Modrinth/GitHub/GitLab nos downloads do `.mrpack`, sem `..` e com teto de 512 MiB por arquivo; modpack escolhido no `config.json` (`selectedInstance`); aspas em qualquer lugar juntam o argumento Java (`-Dteste="a b"` vira um só; um apóstrofo sozinho pega o resto da linha); só os nativos da arquitetura da máquina; importar e instalar fora da fila; modpack que ainda está sendo importado não aparece na lista.

Revisão independente: nenhum crítico. Corrigido em 7db2009: com o importar fora da fila, o card pela metade aparecia e dava para jogar ou apagar.

Ficaram (menores): o `full_view` pode limpar uma escolha feita no mesmo instante; importar que dá certo mas falha ao recarregar a lista mostra erro; duas instalações da mesma versão usam o mesmo arquivo temporário (como na 5.x); sem teto total no `.mrpack`; o ícone da Modrinth é lido inteiro antes do limite de 5 MB; "Preparando…" e "Preparando" para o mesmo estado; não dá para cancelar um importar (como na 5.x); launcher fechado no meio de um importar deixa a pasta escondida.

Para depois: skins e relatórios de falha (5c).

## Fase 5c

Plano: `docs/superpowers/plans/2026-12-11-tauri-fase5c.md` (947e5ae). Commits: 8bbaf1b (skins no core: perfil da Mojang, enviar, voltar ao padrão, capa, biblioteca), edb3cd1 (texto dos relatórios: esconder segredos, cortar, juntar repetidas, mods, Java, RAM, quedas), 0a7afb6 (juntar os arquivos, placa de vídeo e eventos do Windows pelo PowerShell, `hs_err` pendente, `launcher.log`), 5cc9ba9 (teste de rede e envio), c3a4710 (comandos das skins), 1c83b92 (comandos dos relatórios e última saída do jogo), 0015523 (interface no Rust), 4cee2f7 (correção da revisão).

Testes: 473 no core (5 ignorados), 27 na casca, 5 na interface. Clippy limpo com `-D warnings`. Nenhum teste fala com a Mojang ou com o site: servidores de teste próprios.

Teste no app (Erick, 2026-12-11): passou tudo. Skins e capas da conta Microsoft, enviar e voltar ao padrão, arquivo errado avisa, biblioteca (do arquivo, da skin atual, renomear, aplicar como slim, apagar, continua depois de reiniciar), conta offline avisa, relatório de log (sem token, com a placa de vídeo), relatório de queda depois de fechar o jogo pelo Gerenciador de Tarefas, relatório de falha ao abrir.

Diferenças da 5.x: o estado dos relatórios de log (espera de 10 minutos e logs já enviados) fica em `relatorios.json` na pasta do launcher, não no `localStorage`; os relatórios escondem o token de todas as contas salvas (a 5.x escondia só o da conta escolhida); a placa de vídeo vem do Windows (`Win32_VideoController`); o relatório de falha da atualização fica para a fase do atualizador; o SRV do teste de rede não cai para 1.1.1.1/8.8.8.8 (usa o DNS do sistema, com 2 s de limite); um `latest.log` acima de 20 MiB entra só com os primeiros 4 MiB e os últimos 16 MiB, separados por `[... meio cortado ...]` (a 5.x deixava o log de fora quando o Node não conseguia ler).

Revisão independente: nenhum crítico. Corrigido em 4cee2f7: um `latest.log` enorme ocupava umas 5 vezes o tamanho na memória e podia fechar o launcher logo depois de uma queda.

Ficaram (menores): o `queda.txt` sai das linhas do log sem passar pelo esconder (como na 5.x; são só os motivos de desconexão); caminhos curtos do Windows (`JOAOSI~1`) não são escondidos (como na 5.x); dois comandos da biblioteca de skins ao mesmo tempo podem perder uma entrada (como na 5.x; a tela chama um por vez); `falha.txt` guarda a mensagem sem trocar as `{variáveis}` (nenhum erro do abrir tem variável hoje); os títulos de reserva de renomear e apagar skin diferem da 5.x; erros de rede no `conexao.txt` vêm com o texto do reqwest em vez dos códigos do Node.

Com isso a Fase 5 fica completa: só o atualizador do launcher continua de mentira na interface.

## Fase 6a

Plano: `docs/superpowers/plans/2026-12-11-tauri-fase6a.md` (5cfd6da). Commits: f30cbe3 (feeds por canal, marca da atualização e relatório da falha no core), 9fee23f (identidade do beta "Oblyvium Launcher Beta" / `br.com.oblyvium.launcher.beta`, plugin do atualizador com a chave pública `49E3A96FF49883D0`), cde0aac, c6c6fdb e fe32c64 (comandos de buscar, baixar e instalar; a tela dispara as buscas), 3bb4901 (relatório -2 e a tela ligada ao Rust, sem mais nada de mentira), 5902756 (traduções que travavam o `tauri build`).

Testes: 478 no core, 32 na casca, 5 na interface, `i18n:check` sem faltas. Clippy limpo com `-D warnings`. Nenhum teste fala com o site.

Teste no app (Erick, 2026-12-11), beta.1 e beta.2 assinadas com a chave dele e servidas num feed local: passou tudo. Nome do beta na janela e na bandeja; aviso "Atualização 6.0.0-beta.2 disponível"; assinatura trocada baixa e é recusada; instalar com o jogo aberto recusa com "Jogo aberto"; atualização de verdade com o instalador sem cliques e o launcher reabrindo sozinho na beta.2; feed fora do ar mostra o erro e o Jogar segue; marca de falha mostra o relatório da atualização, fechar pelo X apaga a marca e ele não volta. Pastas da 5.x intocadas.

Diferenças da 5.x: o instalador do Windows roda em modo `passive` (janela com barra, sem cliques; a 5.x era silenciosa); feeds JSON separados por canal (`latest-tauri.json` e `latest-tauri-beta.json`) no lugar do `latest.yml`; em release só `https`; a tela é quem faz a primeira busca e repete a cada 30 minutos; build de debug sem `OBLYVIUM_UPDATE_FEED` não busca nada.

Revisão independente: nenhum crítico ou importante. Para a 6b/6c (contratos que esta fase assume): o feed de beta precisa trazer também as versões estáveis (quem está numa beta só lê o feed de beta); o feed só pode anunciar plataformas que têm arquivo (senão macOS e Linux veem erro a cada busca); o instalador precisa vir com `Content-Length` (senão a porcentagem fica em 0); o build do beta precisa trocar a versão do `tauri.conf.json` (6.0.0 lê o feed estável); decidir o `requireSignedVersion` antes do primeiro release publicado.

Ficaram (menores): baixar sem limite de tempo (um servidor que para de mandar dados trava o Jogar até reiniciar); instalar trava a janela no macOS e Linux; uma busca em andamento pode trocar "pronta" por "disponível" na tela; se o Windows não conseguir abrir o instalador, o launcher fica escondido sem ícone na bandeja; instalar ao ficar pronto encerra um download do Descobrir em andamento (como na 5.x); o "Verificar" aparece ativo no build de debug; marca que o launcher não consegue apagar faz o relatório voltar a cada abertura; a troca do identificador zerou uma vez o estado salvo da tela (só nas máquinas de teste).

Próximo: 6b (site aceita o feed do Tauri, `.sig`, `.app.tar.gz` e o feed de beta).

## Fase 6b

Plano: `docs/superpowers/plans/2026-12-11-tauri-fase6b.md` (878b150). Repositório `oblyvium-website`, branch `feat/launcher-tauri-feed` (worktree `oblyvium-website-tauri`, a partir da `origin/master` b7612067). Commits: 89716866 (versões `x.y.z-beta.N` no ticket, nas chaves de release e na política; beta nunca vira versão mínima), 0bfdd542 (`latest-tauri.json` e `latest-tauri-beta.json` em `updates/`, conferidos contra os instaladores e os `.sig`; nginx sem cache nos dois), 7b89f2b6 (seção "Versão de teste" na página `/launcher`, cartões e envio no painel), 215695b0 (correções da revisão final).

Testes: suíte inteira do site com 9304 passando, `tsc` limpo, `pnpm build` passando. Não rodou: `nginx -t` (Docker parado) e a tela no navegador (o site precisa do banco).

Antes desta fase o site recusava o beta na entrada do jogo (`Versão do launcher inválida`) e no registro da chave do VAC.

Revisão final: um crítico e dois importantes, corrigidos em 215695b0. Uma versão de número estável no feed de beta subiria a versão mínima do Windows (agora só o feed estável mexe nela); reenviar a chave de uma versão já publicada num feed do Tauri trocava a chave de quem já tem o beta (agora recusa); a mensagem de chave faltando mandava a staff usar o script da 5.x.

Contratos para a 6c (o que a CI precisa fazer): registrar a chave da versão antes de tudo; trocar os espaços dos nomes por hífen e pôr a versão no nome do `.app.tar.gz` do macOS (os arquivos são imutáveis); enviar instaladores e `.sig` antes do feed; `version` sem `v` na frente; build do beta com versão `-beta.N`; nunca publicar `latest-tauri.json` antes da troca da Fase 8 (ele sobe a versão mínima do Windows em 10 minutos); publicar um `.dmg` para o botão do beta no Mac; conferir o `Content-Length` com `curl -I`; decidir o `requireSignedVersion`. Para decidir: se a 6.0 estável vai ter a mesma identidade do beta (senão quem está no beta vê "6.0.0 disponível" para sempre).

Ficaram (menores): `-beta.01` e `-beta.1` contam como a mesma versão; o `.sig` é lido inteiro na memória; faltam testes de URL com truques codificados; a cópia estável → beta não espera um envio de beta simultâneo; o painel manda dois feeds na ordem da seleção (estável antes do beta falha); o botão do beta no Mac oferece o `.app.tar.gz`; o beta some num sistema sem instalador da 5.x; o texto de assinatura diferente deveria dizer para apagar o `.sig` antes; o "Como publicar" do painel só fala da 5.x; testadores do Android beta passam a levar 403 em vez de 400 no ticket.

Próximo: PR do site, deploy (com o Erick) e 6c (CI com `tauri build`, VAC e publicação).

## Fase 6c

Plano: `docs/superpowers/plans/2026-12-11-tauri-fase6c.md`. Workflow `.github/workflows/tauri.yml`: tag `tauri-v*` compila e publica; `workflow_dispatch` com publicação opcional; PR para `main` só compila (versão `6.0.0-beta.0`, nunca publica). Jobs: versão, testes, VAC (checkout do VacOblyvium em `VAC_REF` com deploy key só leitura), builds de Windows, macOS universal e Linux, feed e limpeza. Commits principais: 063fc50 (o artefato do VAC vai cifrado com AES-256-GCM, `scripts/vac-artifact.cjs`, e é apagado no fim, porque o repositório é público), 3dd8c62 (gatilho de PR), e3b4f92 e 2b57fd3 (testes do Java e das instâncias que só passavam no Windows).

Fora do launcher, para o beta entrar no servidor: VacOblyvium #52 (módulo C da release), oblyvium-backend #29 (`LauncherVersions` aceita `x.y.z-beta.N`; o `/api/launcher/ticket` de produção vai para o backend Java, não para o site) e VacOblyvium #53 (o proxy, `Check.parseVersion`, aceita beta; proxy 26.3-0.28 em produção). As três checagens de versão (site, backend e proxy) seguem a mesma regra: beta vem antes da estável de mesmo número, e entre betas vale o N.

Teste real (Erick, 2026-12-12): o beta.3 foi cancelado no meio e nunca saiu. O beta.4 (eb157be) foi instalado pela página `/launcher` e entrou no servidor. O beta.5 (cf2c325, já com o design novo e as melhorias de modpacks) saiu pela tag, e o beta.4 instalado se atualizou sozinho e reabriu no beta.5. O feed `latest-tauri.json` continua sem publicar.

Para refazer uma publicação, usar "Re-run all jobs", nunca "Re-run failed jobs": o artefato do VAC já foi apagado.

Ficaram (menores): os testes do `publishtauri` não rodam no job de testes da CI; a checagem da versão no nome do arquivo usa `includes` (beta.2 casa com beta.20); o job do feed lê todo `*.json` da pasta; macOS sem `dmg/` não foi testado; o app do Mac não é assinado (Gatekeeper); o `LAUNCHER_PUBLISH_URL` é secret, mas os workflows leem `vars`; o backend não roda testes na CI (`-x test`) e o VacOblyvium não tem CI. Em aberto: qual serviço fica dono das rotas `/api/launcher/*` (backend Java ou o app-integrations do site, que tem as mesmas rotas).

Próximo: 6d (opt-in da 5.x para o beta, com aviso).

## Fase 6d

Plano: `docs/superpowers/plans/2026-12-12-tauri-fase6d.md`. Feito na 5.x, na branch `feat/5x-convite-beta` a partir da `main` (5.4.2), como 5.4.3. Com "Receber versões de teste" ligada, o quadro de Sobre e atualizações mostra "Launcher 6.0 beta disponível" com o aviso de que o beta instala separado e ainda não leva mundos, contas e configurações. No Windows e no Linux, o botão baixa do `latest-tauri-beta.json`, confere a assinatura e abre o instalador (ou o AppImage em `~/Applications`), e a 5.x fecha só depois que o beta ficou de pé por 2 segundos. No Mac, o botão abre `/launcher` no site. A 5.x não é removida (Fase 7).

A conferência é a do tauri-plugin-updater 2.14.1 em Node (`app/assets/js/tauribeta.js`), com a mesma chave pública do `tauri.conf.json`: só o algoritmo `ED`, key id igual, assinatura global sobre o comentário confiável e `version:` igual à do feed. O Electron 39 da 5.x não tem `blake2b512` no `crypto`, por isso entrou o `blakejs` (1.2.1, versão exata). O download só aceita `https://launcher.oblyvium.com.br`, sem redirecionamento, até 300 MB, e passa por `.part` antes de ser trocado.

Commits: 2f06ba8 (assinatura), 1e859cf (feed e download), bdc4491 (tela, IPC e 5.4.3), f04a0fc (correções da revisão final). Testes: 240 passando (1 pulado), os da assinatura também dentro do Electron da 5.4.2 instalada; o instalador real do beta.6 passou na conferência com a chave real e uma versão trocada foi recusada.

Revisão final: nenhum crítico. Corrigido em f04a0fc: o download sumia da tela ao desligar a chave ou trocar de aba, e a 5.x fechava depois sem aviso; um AppImage que morre ao abrir deixava o jogador sem launcher; progresso para janela fechada; redirecionamento para outro host; `.part` sobrando quando a troca falha.

Teste real (Erick, 2026-12-13): a 5.4.3 local, com pasta de dados isolada, mostrou o convite, baixou e abriu o instalador do beta.6, e fechou.

Ficaram: uma mensagem de progresso por pedaço baixado (deveria ser só quando a porcentagem muda); Linux e o botão do Mac sem teste; o instalador fica na pasta temporária depois de instalar.

Próximo: push, PR para `main` e tag `v5.4.3` (com o Erick); depois a Fase 7 (o beta lê mundos, contas e config da 5.x).
