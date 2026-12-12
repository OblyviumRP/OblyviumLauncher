# Reescrita do Oblyvium Launcher em Tauri 2

Data: 2026-12-09. Estado: aprovado pelo Erick em 2026-12-09, revisado no mesmo dia com os números da 5.4.2
(a primeira versão deste documento foi escrita sobre um checkout parado na 4.1.6).
Documento irmão: `2026-12-09-modernizacao-design.md`. Plano da Fase 0: `../plans/2026-12-09-tauri-fase0.md`.

Este é o plano mestre. Cada fase abaixo ganha a própria spec e o próprio plano de implementação
antes de qualquer código (`docs/superpowers/specs/` e `docs/superpowers/plans/`).

## 1. Objetivo e decisões

Trocar o Electron + `helios-core` por Tauri 2 com o núcleo em Rust, mantendo a interface React de `ui/`
e todas as funções que o jogador tem hoje.

Decidido em 2026-12-09:

| Decisão | Escolha |
|---|---|
| Núcleo (contas, distribuição, conteúdo, download, Java, jogo, modpacks dos jogadores, VAC) | Reescrito em Rust, sem Node no pacote |
| Plataformas do primeiro lançamento | Windows x64, macOS Intel e Apple Silicon, e as distribuições Linux mais usadas (Ubuntu/Mint/Debian, Fedora, Arch, openSUSE) em x64, todas juntas |
| Pacotes Linux | `.deb` (Ubuntu, Mint, Debian), `.rpm` (Fedora, openSUSE) e AppImage (Arch e o resto); gerados em Ubuntu 22.04 |
| Migração dos jogadores | Beta instalado ao lado do atual; depois a 5.x atualiza sozinha para a 6.0 |
| Modernização além da paridade | Downloads mais rápidos e revisão da interface (documento irmão) |
| Versão | A linha Tauri começa na 6.0.0 (a 5.x já está em produção) |

## 2. Ponto de partida

Medido em `origin/main` (`e78c2b8`, versão 5.4.2, 2026-12-06):

- Electron 39, `helios-core` 2.3, janela com `nodeIntegration` e sem `contextIsolation`, fuses do Electron ligados.
- Interface em `ui/`: React 19, Vite 8, Tailwind 4, zustand. Ela só conhece o contrato `Backend`
  de `ui/src/backend/types.ts` (103 métodos), com duas implementações: `electron.ts` (1.523 linhas)
  e `mock.ts` (516 linhas, roda no navegador).
- Núcleo em `app/assets/js`: 39 arquivos, 8.169 linhas sem contar as em branco, mais `index.js` (424).
  25 arquivos de teste em `test/`.
- Do `helios-core` o launcher usa: `DistributionAPI`, `FullRepair` (índices da Mojang e da distribuição,
  com um processo filho), descoberta/validação/download de Java, `MicrosoftAuth`, `MojangRestAPI`, `LoggerUtil`.
- Partes que já não usam o `helios-core`: o baixador próprio (`core/baixador.js`), a sincronização de conteúdo
  assinado (`core/conteudo.js`), o instalador de versões para os modpacks dos jogadores
  (`core/instalador.js` + `core/metamodrinth.js`, que roda os processadores do Forge), `.mrpack`, CurseForge
  pelo site, `.oblyvium` (compartilhar adições) e a checagem de Vulkan.
- VAC: módulo N-API em C (`VacOblyvium/launcher-native`), com `provar` (HMAC-SHA256 com a chave da versão)
  e `abrir` (AES-256-GCM do `vac.bin`, que guarda o agente e o mod). O ticket não manda mais impressão da
  máquina desde a 4.1.10 (PR #71); a linha dela na prova fica vazia.
- Distribuição oficial (`distribution.json` 1.0.115, lida em 2026-12-09): 3 servidores, todos
  Minecraft 26.3 com Fabric.
- Atualização: `electron-updater` lendo `latest*.yml` em `launcher.oblyvium.com.br/updates/`; o site valida
  cada yml e exige a chave da versão no do Windows. Instaladores sem assinatura de código.
- Tamanho no Windows: instalador de 94,3 MB (`latest.yml` da 5.4.2) e 342,7 MB instalado.

## 3. O que não é portado

- O caminho do `helios-core` para Forge antigo e LiteLoader nos servidores oficiais (`forgeModList.json`,
  `liteloaderModList.json`, `libraries/java/PackXZExtract.jar`). A distribuição oficial só usa Fabric.
  O Forge dos modpacks dos jogadores continua: ele passa pelo `instalador.js`, que é portado.
- Login Mojang/Yggdrasil (desligado pela Mojang; o tipo `mojang` em `AccountInfo` sai, e contas
  desse tipo que ainda existirem na configuração são removidas na importação).
- `@electron/remote`, `preloader.js`, `ipcconstants.js`, `navigationguard.js` (o Tauri resolve com
  configuração), fuses do Electron, `scripts/verify-ui.cjs`.

Se a staff voltar a publicar um servidor oficial com outro carregador, ele entra como trabalho novo. O núcleo
recusa com erro claro um tipo de módulo que não conhece, em vez de abrir o jogo quebrado.

## 4. Arquitetura

```
OblyviumLauncher/
  ui/                          interface React, como hoje
    src/backend/tauri.ts       nova implementação do contrato Backend
  src-tauri/                   casca Tauri: janela, bandeja, comandos, eventos, updater, Discord
  crates/launcher-core/        biblioteca Rust sem Tauri: tudo que hoje está em app/assets/js
```

`launcher-core` não depende do Tauri. É o equivalente dos "módulos sem DOM" de hoje: roda em
`cargo test` sem janela, e a casca só traduz comandos e eventos.

### Contrato com a interface

O contrato `Backend` não muda, e as telas não são tocadas pela troca de stack. Quatro adaptações em `tauri.ts`:

1. **Leituras síncronas.** Métodos como `servers()`, `profiles()`, `instanceSettings()` e `launcherSettings()`
   são síncronos, e o `invoke` do Tauri é assíncrono. `boot()` recebe do Rust um retrato do estado
   (servidores, instâncias, perfis, contas, configurações) e as leituras saem dele. Cada alteração atualiza
   o retrato e chama o comando; o Rust é quem grava. `describeAdditions` (síncrono, lê um arquivo) vira a
   exceção a resolver na Fase 5: ou o contrato passa a devolver `Promise`, ou o arquivo é lido em `pickAdditions`.
2. **Eventos longos.** `LaunchHandlers` e `TaskHandlers` viram um `Channel` do Tauri com um enum de eventos
   (status, progresso, log, bloqueados, iniciado, saída). `askDownloadJava` é um evento com resposta
   por comando.
3. **Arquivos locais.** Capturas, skins, ícones de instância e artes passam pelo protocolo de assets do Tauri,
   com escopo limitado à pasta de dados.
4. **Arquivo arrastado.** `pathForFile(file)` usa o `webUtils` do Electron. No Tauri o caminho chega pelo
   evento de arrastar e soltar da janela; o método passa a ler o último caminho recebido.

`types.ts` continua escrito à mão. Os DTOs do Rust são testados contra os mesmos exemplos JSON que
o `mock.ts` usa, para o contrato não divergir sem um teste quebrar.

### Mapa dos módulos

| Hoje (JS) | Rust (`launcher-core`) | Observação |
|---|---|---|
| `configmanager`, `profilemanager`, `profiles`, `gamesettings`, `legacymigration`, `servermigration` | `config` | Mesmo formato do `config.json`, gravação por arquivo temporário + rename |
| `distromanager`, `distrosync`, `javadefaults` | `distro` | Timeout de 10 s e cópia local quando o site cai, como hoje |
| `helios-core/dl`, `repairreceiver`, `core/baixador` | `download` | Índice da Mojang, assets, bibliotecas, módulos; preserva as configurações do jogador |
| `core/conteudo` | `conteudo` | Manifestos e pacote da rede assinados (ed25519, mesmas chaves públicas), loja por SHA-256 |
| `core/instalador`, `core/metamodrinth`, `instancias`, `mrpack` | `instancias` | Vanilla, Fabric e Forge (processadores rodados com o Java da instância); importar e exportar `.mrpack` |
| `adicoes` | `adicoes` | Arquivo `.oblyvium`, só hosts permitidos |
| `helios-core/java` | `java` | Procurar, validar, baixar e extrair; Java 25 para Minecraft 26+ |
| `authmanager`, `helios-core/microsoft`, extensão offline | `auth` | Mesmo `AZURE_CLIENT_ID` e mesmo fluxo (janela própria, captura do redirecionamento) |
| `processbuilder`, `launchservice`, `memory` | `launch` | Servidores oficiais (Fabric) e instâncias; argumentos, processo, logs, detecção de início, parar |
| `vulkan` | `launch` | Hoje roda PowerShell com P/Invoke; em Rust carrega o `vulkan-1` direto |
| `vac` | `vac` | Ver seção 5 |
| `contentmanager`, `modrinth`, `curseforge`, `richtext` | `content`, `modrinth`, `curseforge` | Lista de bloqueio da staff nas duas fontes; CurseForge só pelo site; HTML sanitizado no Rust |
| `core/skins` | `skins` | API de serviços do Minecraft e biblioteca local |
| `core/news`, `notifications`, `changelog` | `feeds` | Relógio do servidor pelo cabeçalho `Date`, como hoje |
| `crashreport` | `crash` | Eventos do Windows, quedas de conexão, falha ao abrir, falha da atualização; info de GPU precisa de fonte nova (hoje vem do Chromium) |
| `discordwrapper` | casca | Cliente de Rich Presence em Rust |
| `index.js` | casca | Janela sem moldura, bandeja, progresso na barra de tarefas, instância única |
| `langloader`, `lang/*.toml` | `i18n` no núcleo | As mensagens de status continuam saindo em português e a interface traduz |

## 5. Pontos onde a paridade não pode falhar

Cada um tem um teste de paridade contra o launcher atual antes de a fase fechar.

**Prova e pacote do VAC.** `provar` e `abrir` saem do N-API. Decisão: reaproveitar o `cripto.c` portátil
que o Android já usa (SHA-256, HMAC e AES-256-GCM sem OpenSSL nem BCrypt) com um arquivo novo,
`release_c.c`, que expõe as duas funções em C puro. O cargo compila os dois com o `release_key.h` gerado
no build, como o node-gyp faz hoje; a chave nunca passa pela memória do Rust. Sem as fontes do VacOblyvium,
o launcher compila sem prova, como a 5.x sem `vac_release.node`. Como o agente e o mod não mudam, o proxy
não precisa mudar. Provado na Fase 0.

**Linha de comando do jogo.** Para cada servidor da distribuição e para uma instância de cada carregador
(vanilla, Fabric, Forge), o `launch` do Rust tem que gerar os mesmos argumentos de JVM que o JS gera
(teste dourado: a saída do launcher atual fica gravada como referência).

**Conteúdo assinado.** Os manifestos, o formato `oblyvium-manifesto 1` e o pacote da rede são lidos com as
mesmas chaves públicas; um manifesto com assinatura errada é ignorado, como hoje. Testes com manifestos
assinados por uma chave de teste.

**Configuração, contas e instâncias.** A 6.0 importa o `config.json` da 5.x na primeira abertura: contas,
perfis, servidor escolhido, Java por perfil, memória, avisos já vistos. A pasta de dados
(`.OblyviumLauncher`: `common`, `instances`, `instancias`, Java) é a mesma, então ninguém baixa o jogo de novo
e os modpacks dos jogadores continuam lá. Se o token da Microsoft não renovar depois da importação,
o jogador entra de novo; o resto fica.

**Ticket.** Mesmo endereço (`api.oblyvium.com.br`), mesmo `user-agent`, mesmos campos (incluindo `modpack`
e `modpackVersion`) e mesma reserva do último ticket em disco.

## 6. Atualização, instaladores, CI e site

- **Updater:** plugin oficial do Tauri, com um JSON estático por canal (`version`, `notes`, `pub_date` e
  `platforms` com chaves `windows-x86_64`, `darwin-x86_64`, `darwin-aarch64`, `linux-x86_64`) e uma assinatura
  gerada pelo `tauri signer` em cada artefato: o próprio instalador NSIS no Windows, `.app.tar.gz` no macOS e
  o AppImage no Linux, cada um com o seu `.sig`. A chave privada entra no build por
  `TAURI_SIGNING_PRIVATE_KEY`. O fluxo do jogador continua o de hoje: Jogar avisa, o jogador clica,
  o launcher reinicia. `allowPrerelease` passa a escolher entre o feed estável e o de beta. Segundo a
  documentação lida em 2026-12-09, o plugin pede Rust 1.94 ou mais novo.
- **Instaladores:** NSIS no Windows (WebView2 instalado pelo instalador quando faltar; o modo padrão baixa
  um bootstrapper e precisa de internet), `.dmg` no macOS para x64 e arm64, AppImage no Linux gerado em
  Ubuntu 22.04 (a base que a documentação do Tauri indica para a glibc). Sem assinatura de código, como hoje.
- **Site (`oblyvium-website`):** `updates.ts`, a rota de publicação do CI e a aba "Versões do launcher"
  aceitam hoje só `latest*.yml` e os instaladores do Electron. Precisam aceitar o JSON do Tauri, `.sig` e
  `.app.tar.gz`, com a mesma validação (arquivo citado já enviado, tamanho e hash conferem) e a
  mesma exigência da chave da versão. Os feeds da 5.x continuam no ar durante a transição.
- **CI:** a mesma action `Build`, trocando `electron-builder` por `tauri build`, com cache do Rust,
  `cargo clippy`, `cargo test` e o build da interface. `scripts/publish-update.cjs` passa a mandar os
  artefatos novos.
- **A confirmar na Fase 0:** a action atual chama o `electron-builder` direto, sem `release-key.cjs`;
  ou os lançamentos com VAC saem de uma máquina local, ou saem sem prova (existe uma worktree antiga
  `ci/build-com-vac`, já apagada no GitHub). O plano da Fase 6 depende dessa resposta.

## 7. Testes

- Os 25 testes de `test/` são a especificação: cada um é portado para Rust junto com o módulo.
  Os servidores falsos (`fakeModrinth`, `fakeNotifications`, `fakeCurseForge`) viram servidores HTTP de teste em Rust.
- Testes de paridade da seção 5.
- Telas: Playwright contra `vite dev` com o `mock.ts`, no lugar do `verify-ui.cjs`.
- Antes de cada lançamento, roteiro manual curto nos três sistemas: entrar, baixar, abrir o jogo,
  entrar no servidor, criar e abrir um modpack próprio, atualizar o launcher. O WKWebView do macOS não tem
  driver de automação.

## 8. Fases

Cada fase termina com algo que roda e com o critério de saída verificado.

| Fase | Entrega | Critério de saída |
|---|---|---|
| **0. Prova e medidas** | Esqueleto Tauri abrindo `ui/dist` com o `mock.ts` nos três sistemas; prova do VAC em Rust; medidas da 5.4.2 | Início a 60 fps (ou modo de efeitos reduzidos decidido) no WKWebView e no WebKitGTK; `provar` e `abrir` idênticos aos atuais; perguntas da seção 6 respondidas. **Portão: se algo falhar aqui, o plano é revisto antes de continuar.** |
| **1. Casca e contrato** | Janela sem moldura, bandeja, instância única, `tauri.ts` com o retrato, `config` lendo e gravando o formato atual | Todas as telas navegam; configurações persistem; importação do `config.json` da 5.x testada |
| **2. Contas e distribuição** | Login Microsoft e offline, renovação de token, distribuição com cópia local, status dos servidores, notícias, notificações, novidades | Testes portados passam; login real nos três sistemas |
| **3. Download, conteúdo e Java** | Verificação e download dos arquivos, conteúdo assinado e pacote da rede, Java | Instalação limpa do servidor principal termina e bate hash a hash com a feita pela 5.x |
| **4. Jogo e VAC** | Argumentos, processo, console, parar, Discord, ticket, VAC, aviso de memória, checagem de Vulkan | Teste dourado dos argumentos; entrar no servidor de produção com conta Microsoft e offline nos três sistemas |
| **5. Conteúdo do perfil e modpacks dos jogadores** | Modrinth e CurseForge, mods opcionais, skins, capturas, relatórios de falha, instâncias (criar, instalar versão e Forge, `.mrpack`, mundos, arquivos), `.oblyvium` | Testes portados passam; todos os métodos do contrato implementados (nenhum stub) |
| **6. Lançamento** | Updater, instaladores, CI, mudanças no site | Atualização de uma 6.0.0-beta.1 para beta.2 pelo feed real nos três sistemas |
| **7. Beta paralelo** | "Oblyvium Launcher Beta", com identificador próprio, instalado ao lado da 5.x e usando a mesma pasta de dados | Critérios da seção 9 |
| **8. Corte** | 5.x atualiza para a 6.0; remoção do código Electron | Seção 9 |

Perfis, `javaConfig`, `servermigration` e a cópia da memória global para cada servidor saíram da Fase 1 para a 2, porque dependem da distribuição (decidido em 2026-12-10).

As fases 2 a 5 dependem da 1. A 3 e a 5 podem andar em paralelo com a 2; a 4 precisa da 2 e da 3.

**Congelamento.** A linha 5.x recebeu 37 commits entre 2026-11-07 e 2026-12-06, com funções grandes
(modpacks dos jogadores, CurseForge, conteúdo assinado). Função nova na 5.x durante a reescrita tem que ser
portada depois. Regra proposta: a partir do início da Fase 1, a 5.x recebe só correções; função nova
entra direto na 6.x. Cada fase começa relendo o `git log` do módulo que vai portar.

## 9. Beta e corte

**Beta.** Aplicativo separado, com nome e identificador próprios, para não brigar com o atalho e o
desinstalador da 5.x. Importa a configuração na primeira abertura e compartilha a pasta de dados.
Sai do beta quando: duas semanas sem falha que impeça jogar; taxa de falha ao abrir o jogo igual ou menor
que a da 5.x no mesmo período (pelos relatórios de falha que o site já recebe).

**Corte.** Primeiro testar o caminho sem código novo: publicar no feed da 5.x um `latest.yml` cuja
versão 6.0.0 aponta para o instalador do Tauri. No Windows o `electron-updater` baixa, confere o SHA-512
e executa o instalador; no Linux troca o AppImage. Se isso funcionar, não existe versão-ponte. Onde não
funcionar (o macOS é o candidato), sai uma última 5.x que baixa o instalador novo, confere o hash e o abre.
O instalador da 6.0 remove a instalação antiga sem apagar os dados.

O feed da 5.x fica congelado apontando para a 6.0. O código Electron (`index.js`, `app/`,
`electron-builder.yml`, dependências) é removido do repositório quatro semanas depois do corte, quando
voltar atrás deixa de ser opção.

**Voltar atrás.** Até a remoção, basta republicar a 5.x no feed antigo. A 6.0 importa a configuração
copiando, sem apagar o `config.json` da 5.x; os dois usam a mesma pasta de dados.

## 10. Riscos

| Risco | Efeito | Resposta |
|---|---|---|
| WebKitGTK lento com desfoque e parallax, ou tela preta em placas NVIDIA | Início travado no Linux | Medido na Fase 0; modo de efeitos reduzidos por plataforma |
| WebKit antigo sem o que o Tailwind 4 usa (Safari 16.4 ou mais novo) | Cores e camadas erradas no macOS antigo ou no Linux | Conferido na Fase 0; a versão mínima de macOS sai dessa conferência |
| Prova do VAC diferente | Jogador barrado no proxy | Teste de paridade na Fase 0, antes de qualquer outra coisa |
| Argumentos do jogo diferentes | Jogo não abre ou abre sem mod | Teste dourado na Fase 4 |
| Três webviews diferentes em vez de um Chromium | Diferenças visuais e de API | A interface já roda no navegador com o `mock.ts`; Playwright roda Chromium e WebKit |
| Windows sem WebView2 (Windows 10 antigo) | Launcher não abre | O instalador instala o WebView2; conferir o caso offline na Fase 6 |
| macOS arm64 recusa app sem assinatura | "App danificado" | Conferido na Fase 0 (como a 5.4.2 sai hoje e como sai o esqueleto) |
| Antivírus acusando binário Rust novo e sem assinatura | Instalação bloqueada | Acompanhar no beta; assinatura de código ficou fora por decisão |
| 5.x continuar ganhando funções no meio da reescrita | Trabalho dobrado, data do corte escorrega | Congelamento da seção 8 |

## 11. Fora do escopo

- Assinatura de código e login Microsoft pelo navegador (oferecidos e não escolhidos).
- Guardar tokens no cofre do sistema: continuam no `config.json`, como hoje.
- Android: o MojoLauncher continua sendo o fork do Pojav. O Tauri para celular não hospeda a JVM
  nem o renderizador que o Pojav traz.
- Forge antigo e LiteLoader nos servidores oficiais, contas Mojang (seção 3).

## 12. Tamanho

Estimativa grosseira, em semanas de trabalho focado de uma pessoa com assistência, sem contar o
calendário do beta: Fase 0, uma; Fase 1, uma e meia; Fase 2, uma e meia; Fase 3, duas e meia; Fase 4, duas;
Fase 5, três; Fase 6, uma e meia. Total perto de treze semanas, mais duas a quatro de beta.
A Fase 0 existe para corrigir essa conta cedo.
