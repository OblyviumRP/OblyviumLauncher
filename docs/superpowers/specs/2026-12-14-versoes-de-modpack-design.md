# Versões de modpack: avisar, atualizar e escolher (6.0)

Data: 2026-12-14. Branch: `feat/modpack-versoes`, a partir da `teste/tudo-junto` (0afc99e).

## Por que

Os modpacks do Modrinth e do CurseForge recebem versões novas. Hoje, no 6.0, o jogador instala sempre a mais nova e depois fica preso nela: não fica sabendo que saiu outra, não consegue atualizar e não consegue escolher uma versão específica, nem para voltar. A única saída é reinstalar, o que cria outro modpack e deixa os mundos para trás.

## Objetivos

1. **Avisar** na página do modpack que existe uma versão mais nova.
2. **Atualizar ou não**: um botão. Nada é atualizado sozinho.
3. **Escolher a versão**: ao instalar pelo Descobrir e depois, na página do modpack, para subir ou para voltar.
4. **Backup antes de trocar** e um botão "Voltar à versão anterior".

## O que acontece numa troca de versão (decidido pelo Erick: "o pack manda")

- Os arquivos que vieram da versão instalada do pack são removidos e os da versão escolhida entram no lugar. Isso inclui as configs do pack: um ajuste que o jogador fez numa config que veio do pack se perde. O backup cobre esse caso.
- Os mods, resource packs e shaders que o **jogador** adicionou ficam.
- Os mundos (`saves`) ficam.
- Se a versão escolhida usa outra versão do Minecraft ou outro loader, a instância passa a usar a da versão escolhida.

## Fora do escopo

- Atualizar sozinho ou em segundo plano. Isso continua só para os servidores oficiais.
- Fazer isso na 5.x. Decisão do Erick: só no 6.0.
- Modpacks importados de um arquivo `.mrpack` (`source.kind == "mrpack"`): eles não têm projeto de onde buscar versões, então não ganham aviso nem lista.
- Os servidores oficiais da Oblyvium, que têm o próprio atualizador.
- Juntar configs (manter o ajuste do jogador e a mudança do pack ao mesmo tempo).
- Mais de um backup por modpack.

## Anti-objetivos (seria um fracasso mesmo funcionando)

- Perder um mundo ou um mod que o jogador adicionou.
- Deixar o modpack meio trocado (metade da versão antiga, metade da nova) depois de uma falha de rede, sem como voltar.
- Atualizar enquanto o jogo daquele modpack está aberto.

## Restrições

- O código fica no core Rust (`crates/launcher-core`) e nos comandos do Tauri (`src-tauri`). A interface React é a mesma de hoje (`ui/src/pages/instance.tsx`, `project.tsx`).
- As mesmas conferências de hoje continuam valendo: URL permitida (`allowed_url`/`checked_url`), hash de cada arquivo e caminho seguro (`BadPath`).
- Os arquivos bloqueados do CurseForge passam pelo fluxo que já existe, "Faltam N arquivos" (`pending`/`take_downloads`).
- Os textos para o jogador são em pt-BR, com as chaves em `en.ts`/`es.ts`, e o `i18n:check` tem que passar. Os identificadores ficam em inglês.
- Os testes não usam a internet: usam os falsos que já existem (`modrinth/fake.rs`, `curseforge/fake.rs`).

## Caminhos considerados

1. **Reler a versão antiga (escolhido).** Na troca, o launcher baixa o índice da versão instalada (o `modrinth.index.json` do `.mrpack` ou o `manifest.json` do zip do CurseForge, achados pelo `versionId`/`fileId` gravado em `source`). Com isso ele sabe quais arquivos eram do pack e o que sobra é do jogador. Funciona para os modpacks já instalados e é um caminho de código só. Custa um download a mais por troca: o arquivo da versão antiga, de 1 a 20 MB no CurseForge.
2. **Gravar a lista de arquivos na instalação.** É mais rápido, mas os modpacks já instalados não têm a lista e precisariam do caminho 1 mesmo assim. Seriam dois caminhos.
3. **Apagar as pastas do pack e reinstalar.** É o mais simples, mas apaga os mods do jogador, o que contradiz a decisão de que "o pack manda".

O Erick escolheu o 1.

## Como funciona

### Quais arquivos são "do pack"

Os arquivos do pack numa versão são:
- os itens de `files` do índice, com o caminho de cada um (Modrinth) ou o arquivo de cada `fileId` na pasta da categoria dele (CurseForge);
- tudo o que está dentro de `overrides/` (e `client-overrides/` no Modrinth), com o caminho relativo à pasta do jogo.

Remover a versão antiga apaga só esses caminhos, e só os que ainda existem. Uma pasta que ficar vazia pode ser apagada. Nada fora dessa lista é tocado, com duas exceções:

- **Mod do pack desligado ou atualizado pelo jogador** (decisão minha): também conta como do pack. O nome `X.disabled` de um caminho do pack sai junto. Um mod em `mods/`, `resourcepacks/` ou `shaderpacks/` cujo **projeto** é um dos projetos do pack antigo também sai, porque é o mod do pack que o jogador atualizou com outro nome. O projeto é identificado como o `profile_content` já faz hoje (hash no Modrinth, fingerprint no CurseForge). Se o jogador tinha desligado o mod e a versão nova traz o mesmo projeto, ele entra desligado. Sem isso, o jogo ficaria com o mod duplicado.
- **Nunca são removidos nem sobrescritos numa troca** (decisão minha), mesmo que estejam nos `overrides`: `saves/`, `options.txt`, `servers.dat` e `screenshots/`. Numa instalação nova esses arquivos entram normalmente, como hoje. Numa troca, ficam os do jogador.

### Aviso de versão nova

Ao abrir a página de um modpack com `source.kind` `modrinth` ou `curseforge`, o launcher busca a versão mais nova compatível com o pack, usando as funções `modpack_version`/`modpack_file` que já existem. Se ela for **mais nova pela data de publicação** que a gravada, a página mostra "Versão nova disponível: {versão}" com o botão "Atualizar". Comparar por data, e não por "diferente", é decisão minha: quem voltou de propósito a uma versão antiga ou instalou um beta mais novo não fica vendo um aviso errado para sempre. Se a busca falhar (sem internet, por exemplo), a página não mostra nada e não dá erro.

### Escolher a versão

- **Página do modpack:** o botão "Versões" abre uma lista com as versões do pack (nome da versão, Minecraft, loader e data), da mais nova para a mais antiga, com a instalada marcada. Escolher uma versão e confirmar faz a troca, para cima ou para baixo.
- **Descobrir (`project.tsx`):** o botão "Criar modpack" continua instalando a mais nova. Ao lado dele, um seletor de versão permite instalar outra.

O core precisa de uma função nova para listar as versões de um modpack, para cada fonte.

### A troca (atualizar ou escolher outra versão)

1. Recusar se o jogo desse modpack estiver aberto, ou se já houver uma troca ou instalação em andamento nele.
2. **Backup:** copiar a pasta da instância e o registro dela (`source`, `mc_version`, loader) para a área de backup do launcher, substituindo o backup anterior desse modpack. Ficam de fora `logs`, `crash-reports` e `screenshots`. Os `saves` **entram** no backup, porque abrir uma versão nova do Minecraft converte os mundos e eles não voltam sozinhos para a versão antiga.
3. Baixar o índice da versão instalada e o da escolhida.
4. Baixar e conferir todos os arquivos liberados da versão escolhida para uma pasta temporária, antes de mexer na instância.
5. Remover os arquivos do pack antigo, colocar os do novo e atualizar o registro (`source`, `mc_version`, loader e versão do loader).
6. CurseForge com arquivos bloqueados: a troca termina na tela "Faltam N arquivos", a mesma da instalação. Decisões minhas para esse estado, porque o fluxo atual (a marca `.importando` e o `cancel_pending`, que apaga a pasta) apagaria os mundos:
   - o modpack **continua na lista** e o botão Jogar fica travado até completar;
   - **"Cancelar" restaura o backup**, nunca apaga a pasta;
   - "Voltar à versão anterior" também fica disponível e faz o mesmo que "Cancelar".
   Para isso a troca usa uma marca própria, diferente da `.importando`.
7. Se qualquer passo de 3 a 5 falhar, o launcher restaura o backup sozinho e mostra o erro. A instância nunca fica no meio do caminho.

Os passos mostram progresso na barra de tarefas que já existe, a mesma da instalação.

### Voltar à versão anterior

Se existe backup, a página mostra "Voltar à versão {anterior}". Ao confirmar, o launcher avisa que o que mudou desde a troca, inclusive o progresso nos mundos, será perdido. Depois troca a pasta e o registro pelos do backup e apaga o backup.

## O que fica para quem constrói

- Onde ficam os backups dentro da pasta de dados do 6.0, e o formato (cópia de pasta ou zip).
- Os nomes das funções e dos comandos do Tauri.
- Como reaproveitar a instalação que já existe (`install_from_modrinth`, `curseforge::modpack::install`) para baixar uma versão escolhida, em vez de duplicar o código.
- O layout exato do aviso, da lista de versões e do seletor, seguindo os componentes que já existem (`Dialog`, `Button`, `SelectOption`).
