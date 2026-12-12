# Melhorias dos modpacks no launcher 6.0 — desenho

Data: 2026-12-12. Base: branch `feat/tauri-fase0` (até eb157be), launcher em Tauri 2 + Rust, publicado como 6.0.0-beta.N.

## Intenção

O Erick quer que o launcher 6.0 tenha o que os launchers mais usados (Prism, Modrinth App, CurseForge App, Lunar, Feather) já oferecem para quem cuida dos próprios modpacks, e que o jogador do servidor oficial perca menos tempo e abra menos tickets. As oito melhorias saíram de uma lista comparando o launcher com esses apps; o Erick escolheu estas e decidiu os pontos abertos na conversa.

## Metas

1. **Menu de três pontinhos** em cada modpack da lista "Seus modpacks" da barra lateral (`ui/src/components/layout/sidebar.tsx`, `InstancesNav`): Jogar, Editar, Configurações rápidas, Abrir pasta, Reparar, Duplicar, Excluir.
2. **Discord Rich Presence** também nos modpacks do jogador e com botões.
3. **Reparar**: conferir de novo todos os arquivos de um modpack ou servidor e baixar o que estiver errado.
4. **Modpacks do CurseForge**: buscar, instalar e atualizar pela aba Descobrir, como os do Modrinth.
5. **Predefinições de desempenho**: Leve, Equilibrado, Alto, Personalizado.
6. **Atualizar em segundo plano** o pack dos servidores oficiais.
7. **Tempo de jogo por modpack** visível.
8. **Compartilhar log em um clique** pelo mclo.gs.
9. **Modpacks oficiais fixos na barra lateral**, para chegar ao Jogar mais rápido (pedido do Erick depois da aprovação).

## Fora do escopo

- Atualizar sozinho os modpacks do jogador (pode quebrar mundo; continua manual).
- Atualizar um modpack do CurseForge ou do Modrinth já instalado para uma versão nova do pack. Hoje nem o `.mrpack` tem atualização; quando vier, vem para os dois juntos (decisão minha, depois da revisão).
- Mexer em shaders ou instalar/remover mods pelo preset de desempenho.
- Página de log no site da Oblyvium (o Erick escolheu o mclo.gs).
- Amigos online, loja, cosméticos, tema, novas línguas.
- Correção de versões beta no proxy do VAC (`Check.java` do VacOblyvium, branch `fix/proxy-beta-versions`): é outro trabalho, em andamento à parte.

## Anti-metas (falha mesmo funcionando)

- Algo que deixe o jogador entrar no servidor oficial com conteúdo fora do pack oficial (o VAC e o "modpacks oficiais" continuam valendo; nada disto muda o que o servidor aceita).
- Enviar ao mclo.gs token, chave ou caminho com o nome do usuário do Windows.
- Atualização em segundo plano que atrapalhe o jogo aberto ou baixe durante a partida.
- Preset que apague configurações que o jogador fez à mão sem ele pedir.

## Restrições

- Fidelidade à 5.x onde ela já tinha a função (Discord: `discordwrapper.js`). O que é novo não tem par na 5.x.
- Identificadores em inglês; texto ao jogador em pt-BR com as chaves no i18n (`ui/src/i18n/en.ts` e `es.ts` recebem as traduções).
- Testes nunca falam com a internet (há `fake.rs` para Modrinth e CurseForge; o mclo.gs ganha um falso igual).
- A chave do CurseForge fica no servidor: o launcher só fala com `https://api.oblyvium.com.br/api/launcher/curseforge`, atendido pelo `oblyvium-backend` (Java). O site tem uma cópia dessa rota, mas o Traefik manda para o backend.
- Ordem manual de listas é por arrastar, nunca campo numérico (regra do Erick).
- Sem chaves ou segredos novos.

## O que já existe (e muda o tamanho de cada item)

| Item | Hoje |
|---|---|
| Menu | `update_instance`, `duplicate_instance`, `remove_instance`, `set_instance_icon` existem (`src-tauri/src/instances.rs`); a página do modpack (`ui/src/pages/instance.tsx`) já tem Duplicar, Excluir, Abrir pasta, memória, janela, Java. Falta só o menu na barra. |
| Discord | `crates/launcher-core/src/discord.rs` e `play.rs` (`launcher_presence`, "Aguardando Cliente..") portados da 5.x; liga/desliga em `launcher_settings().discord_presence`. Só aparece com o `discord` da distribuição e do servidor; num modpack do jogador não aparece nada. Sem botões. |
| Reparar | O Jogar confere arquivos com `VerifyCache` (`download/cache.rs`), que pula o que já conferiu. |
| CurseForge | `crates/launcher-core/src/curseforge/` instala mods, resource packs e shaders (classId 6, 12, 6552) pelo proxy. Instalação de modpack (`.mrpack`) existe para o Modrinth em `instances/mrpack.rs` e `install_modpack`. O proxy do backend (`CurseForgeRoutes.java`) libera: `v1/mods/search`, `v1/mods/{id}/description`, `v1/mods/{id}/files`, `v1/mods/{id}/files/{id}`, `v1/categories`, `POST v1/mods` (até 500 ids), `POST v1/fingerprints/432`. **Não libera `POST v1/mods/files`** (arquivos em lote). |
| Desempenho | `config/ram.rs` lê a RAM do PC (`total_memory`, `sysinfo`) e calcula limites; memória global em `javaConfig[servidor].maxRAM` e própria por modpack (`ramMb`). |
| Segundo plano | Não existe. O atualizador do launcher confere o feed de tempos em tempos (log mostra a cada 30 min). |
| Tempo de jogo | `playTimeMs` e `lastPlayed` já são gravados por modpack (`play.rs:430`, `:568`); a interface não mostra. |
| Log | Aba Logs na página do modpack (`Logs` de `ui/src/pages/profile.tsx`) e a tela Console (`console.tsx`). Relatório de queda esconde tokens das contas (Fase 5c). |

## Abordagens

Para quase todos os itens há um caminho óbvio dentro do que o código já faz; as alternativas descartadas ficam registradas.

- **CurseForge, mods bloqueados** (decidido pelo Erick: *baixar manualmente*). Alternativas: recusar o modpack inteiro (simples, mas muitos modpacks populares ficam de fora) ou pular os bloqueados (o modpack abre quebrado). Escolhido: como o Prism, listar os que faltam com link para a página de cada um; o jogador baixa no navegador; o launcher vigia a pasta Downloads, reconhece o arquivo pelo fingerprint/hash e continua.
- **CurseForge, arquivos em lote**. Alternativas: um GET por arquivo pelo proxy (sem mexer no backend, mas 200+ chamadas por modpack e risco de limite) ou liberar `POST v1/mods/files` no proxy (uma mudança pequena no `CurseForgeRoutes.java`, mesmo padrão do `POST v1/mods`). Escolhido: liberar o lote no backend (minha decisão; o site recebe a mesma linha para não divergir).
- **Log** (decidido pelo Erick: *mclo.gs*). Alternativa descartada: página no site da Oblyvium.
- **Atualizar em segundo plano** (aprovado pelo Erick): só o pack dos servidores oficiais, não os modpacks do jogador. Alternativa descartada: atualizar tudo sozinho.
- **Preset de desempenho** (aprovado pelo Erick): memória + JVM em todo lugar; `options.txt` só nos modpacks do jogador. Alternativa descartada: mexer em shaders/mods.

## Desenho por item

### 1. Menu de três pontinhos

- Botão `⋯` em cada linha de `InstancesNav`, visível ao passar o mouse e sempre no foco do teclado; com a barra recolhida, o menu sai pelo clique direito no ícone.
- Itens: **Jogar**, **Editar** (abre a página do modpack na aba Configurações), **Configurações rápidas** (popover com memória do modpack, tela cheia e preset de desempenho — os campos que já existem em `update_instance`), **Abrir pasta**, **Reparar** (item 3), **Duplicar**, **Excluir** (mesma confirmação da página: "A pasta do modpack … vai para a lixeira do sistema.").
- Itens indisponíveis com o jogo aberto ou durante uma instalação ficam desabilitados pela mesma trava `hold` do Jogar.
- Só interface: nenhum comando novo além do Reparar.

### 2. Discord Rich Presence

- Modpack do jogador: com o status ligado, mostra "Jogando <nome do modpack>" e "Minecraft <versão> · <loader>", com o `clientId` da distribuição. Sem nome do mundo nem servidor de terceiros.
- Botões (a API de atividade aceita até dois): "Baixar o Oblyvium Launcher" (`https://oblyvium.com.br/launcher`) sempre; "Entrar no Discord" com o convite lido de um campo novo `discord.inviteUrl` na raiz da distribuição (hoje ela tem só `clientId`, `smallImageKey`, `smallImageText`). Sem o campo, só o primeiro botão.
- `clientId`: o da raiz da distribuição (`discord.clientId`), o mesmo que o launcher já usa.
- Servidor oficial: mantém o texto da 5.x, só ganha os botões.
- Respeita o liga/desliga atual. Sem Discord aberto, nada muda (a thread já tenta de novo).

### 3. Reparar

- Comando novo `repair(server_or_instance_id)`: esquece as entradas do `VerifyCache` daquele perfil, roda a preparação completa e baixa o que faltar ou estiver diferente.
- Servidor oficial: Mojang, Java, loader e pack da distribuição (a distribuição tem o hash de tudo).
- Modpack do jogador: Mojang, Java e loader. Os mods do pack só entram se o launcher tiver o hash guardado deles (conteúdo instalado pelo launcher com metadados); o launcher não cria um índice novo para isso. Modpacks de betas anteriores ficam só com Mojang, Java e loader (decisão minha, depois da revisão).
- O que o jogador mudou (mundos, configs, capturas, mods sem hash conhecido) nunca é tocado.
- Mostra progresso como o Jogar e termina com "N arquivos corrigidos" ou "Tudo certo".
- Não apaga mundos, configs, capturas nem mods que o jogador adicionou sem hash conhecido.
- Disponível no menu (item 1) e na página do servidor/modpack.

### 4. Modpacks do CurseForge

- **Descobrir**: na aba de modpacks, um seletor Modrinth | CurseForge; a busca do CurseForge usa `v1/mods/search` com `classId=4471`.
- **Instalar**: baixa o zip do arquivo escolhido (`downloadUrl` do arquivo), lê o `manifest.json` (`minecraft.version`, `modLoaders` com `forge-x`/`fabric-x`, `files[{projectID, fileID, required}]`, `overrides`), cria o modpack do jogador com `source` apontando para o CurseForge (`cf:<id>` e o `fileID`), copia `overrides` para a pasta do jogo e baixa os arquivos.
- **Arquivos em lote**: `POST v1/mods/files` com `{"fileIds": [...]}` (até 1000 por chamada; dividir se passar). Exige liberar essa rota em `CurseForgeRoutes.writeBody` do `oblyvium-backend` (`src/main/java/br/com/oblyvium/backend/launcher/domain/CurseForgeRoutes.java`), com a mesma validação do `POST v1/mods` (`ids(body, "fileIds", 1000, List.of("fileIds"))`), resposta repassada como vem. O site tem a cópia dessa lista na rota do curseforge do launcher (`src/lib/launcher/curseforge*` / `src/app/api/launcher/curseforge`): recebe a mesma regra para não divergir. Um PR em cada repositório; o do backend precisa estar no ar antes do beta que traz o CurseForge.
- **Opcionais** (`required: false` no manifest): não são instalados; a página do modpack não lista. Mesmo padrão do Prism sem o diálogo de escolha (decisão minha).
- **Bloqueados** (`downloadUrl` nulo; essa é a definição, sem outras heurísticas): tela "Faltam N arquivos" com nome do mod, nome do arquivo e botão "Abrir página" (`https://www.curseforge.com/minecraft/<classe>/<slug>/download/<fileID>`, slug vindo de `POST v1/mods`). O launcher vigia a pasta Downloads do usuário enquanto essa tela está aberta, confere cada arquivo novo pelo fingerprint do CurseForge (o mesmo `murmur2` que o `POST v1/fingerprints` usa) ou pelo tamanho + nome, e move para `mods/` (ou `resourcepacks/`, `shaderpacks/`). Quando todos chegam, a instalação continua sozinha. "Cancelar" deixa o modpack sem ser criado (mesma marca `.importando` do `.mrpack`).
- Loaders aceitos: os que o launcher já instala (Fabric, Forge). Quilt e NeoForge recusam com mensagem clara.

### 5. Predefinições de desempenho

- Opção global em Configurações > Jogo e por modpack (Configurações rápidas e página): **Leve**, **Equilibrado**, **Alto**, **Personalizado**.
- Memória: Leve 3 GB, Equilibrado 4 GB, Alto 6 GB, nunca acima de metade da RAM total nem abaixo do mínimo do servidor (`ram.rs` já calcula `absolute_max_ram`/`absolute_min_ram`).
- JVM: argumentos de GC por preset (G1 com pausas curtas no Equilibrado e Alto; heap menor e sem flags agressivas no Leve). Personalizado mantém o que o jogador digitou.
- Sugestão: ao lado do seletor, "Sugerido para este PC (16 GB): Equilibrado".
- Estado inicial de quem já usa o launcher: **Personalizado**, com a memória e os argumentos que já tem; nada muda sem o jogador escolher um preset. Instalação nova começa no preset sugerido.
- Mudar memória ou argumentos à mão troca o preset para Personalizado.
- Precedência: o preset do modpack (ou a memória própria, `ramMb`) ganha do global; o global vale para todos os servidores oficiais (grava o `maxRAM` de cada um em `javaConfig`).
(Decisões minhas, depois da revisão.)
- Modpack do jogador com Sodium ou Embeddium instalado: o preset também grava no `options.txt` a distância de renderização (Leve 6, Equilibrado 10, Alto 16) e `graphicsMode` (rápido, rápido, chique), só na hora de aplicar o preset e só essas chaves.
- Servidor oficial: só memória e JVM (o `options.txt` do pack oficial já é protegido pela lógica de configurações do jogador).

### 6. Atualizar em segundo plano

- Com o launcher aberto, sem jogo rodando e sem Jogar/Reparar/instalação em andamento: a cada 30 minutos baixa a distribuição pelo mesmo caminho que o launcher já usa (grava o mesmo cache, que o Jogar usa depois); se a versão de algum servidor oficial mudou, baixa os arquivos da Mojang e do pack desse servidor em baixa prioridade.
- Os downloads usam o motor atual, que grava em arquivo parcial e só renomeia no fim; um download interrompido não deixa arquivo pela metade com o nome final.
- Para na hora se o jogador clicar em Jogar, abrir o jogo ou começar outra tarefa; retoma no ciclo seguinte. Não instala o loader nem mexe na pasta do jogo: só deixa os arquivos no cache/pasta comum, para o Jogar só conferir.
- Opção em Configurações > Launcher: "Baixar atualizações dos servidores em segundo plano", ligada por padrão.
- Só servidores oficiais.

### 7. Tempo de jogo

- Mostrar `playTimeMs` e `lastPlayed` na página do modpack (cabeçalho: "12 h 30 min jogadas · último jogo há 2 dias") e como dica ao passar o mouse na barra lateral.
- Nada novo a gravar.

### 9. Modpacks oficiais na barra lateral

- Seção "Servidores oficiais" acima de "Seus modpacks" em `sidebar.tsx`, com os servidores `kind === 'official'` da distribuição, na ordem dela. Fixa: o jogador não remove nem reordena.
- Clique: `selectServer(id)` e vai para o perfil (`/perfil`), como o clique num modpack do jogador já faz.
- Ao passar o mouse (e no foco do teclado): botão ▶ que seleciona e já aperta o Jogar. Com o jogo aberto, o item do servidor em jogo mostra o mesmo indicador de "jogando" dos perfis.
- Barra recolhida: só os ícones (`ServerIcon`), com o nome na dica, como os modpacks.
- Sem menu de três pontinhos nos oficiais além de Jogar, Reparar e Abrir pasta (nada de excluir ou duplicar).
(Desenho meu a partir do pedido.)

### 8. Compartilhar log

- Botão "Compartilhar log" na aba Logs do modpack/servidor e na tela Console.
- Antes de enviar: aviso curto ("O log vai para o mclo.gs, um site público. Seu nick fica visível."), com "não perguntar de novo" gravado nas configurações do launcher. O nick não é apagado (é o que a staff precisa para ajudar); só o aviso.
- Limpeza antes do envio: tokens de conta (mesma função do relatório de queda), `accessToken`/`clientToken` nos argumentos, e o caminho da pasta do usuário trocado por `~`.
- Envio: `POST https://api.mclo.gs/1/log` com o conteúdo; o link volta, vai para a área de transferência e aparece num aviso com "Abrir".
- Limite do mclo.gs: logs muito grandes são cortados nas últimas linhas antes do envio (o limite exato fica com o builder, conferido na documentação do mclo.gs).

## Ordem

1. Servidores oficiais na barra, menu, Reparar, tempo de jogo, Discord (pequenos, só launcher).
2. Predefinições de desempenho e atualizar em segundo plano (só launcher).
3. Log no mclo.gs (só launcher) e modpacks do CurseForge (launcher + backend + site).

Cada etapa sai num beta.

## Deixado para quem constrói

- Ícones, espaçamentos e textos exatos dos menus, dentro do visual atual.
- Os argumentos de GC exatos de cada preset.
- Como vigiar a pasta Downloads (polling simples ou `notify`).
- O corte do log para o limite do mclo.gs.
