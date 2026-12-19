# Modernização do Oblyvium Launcher

Data: 2026-12-09. Estado: aprovado pelo Erick em 2026-12-09, revisado no mesmo dia com os números da 5.4.2.
Documento irmão: `2026-12-09-reescrita-tauri-design.md` (as fases citadas aqui são as de lá).

Três blocos: o que a troca de stack já moderniza, os downloads mais rápidos e a revisão da interface.
Os dois últimos foram escolhidos em 2026-12-09; assinatura de código e login Microsoft pelo navegador
foram oferecidos e ficaram de fora.

## 1. O que a reescrita já entrega

Nada aqui é trabalho extra: vem das fases 1 a 6.

| Tema | Hoje (5.4.2) | Depois (6.0) |
|---|---|---|
| Isolamento da interface | `nodeIntegration` ligado e sem `contextIsolation`: um script injetado na janela tem acesso ao sistema | A interface não tem Node; só chama os comandos que a casca expõe, com escopo de arquivos limitado |
| Atualização | Confere SHA-512 de um yml servido pelo mesmo host | Cada artefato tem assinatura; a chave privada fica fora do site |
| Lógica do ticket e do VAC | JavaScript dentro do `asar` (os fuses do Electron dificultam trocar o `asar`, mas o código continua legível) | Compilada no binário |
| Tamanho | Instalador de 94,3 MB, 342,7 MB instalado (Windows) | Webview do sistema; número real medido na Fase 0 |
| Dependências | `helios-core` feito para Forge e contas Mojang, com remendos por cima (timeout da distribuição, Java 25, reparo que preserva configurações) | Só o que o Oblyvium usa, escrito para ele |
| Processos auxiliares | Processo filho para verificar arquivos; PowerShell para a checagem de Vulkan | Tarefas dentro do próprio processo |

A memória em uso fica sem número de propósito: só entra no documento depois de medida (Fase 0).

## 2. Downloads mais rápidos

### Medir antes

A 5.4.2 já baixa em paralelo em pelo menos um ponto (`core/conteudo.js` usa 12 downloads simultâneos), e o
`helios-core` provavelmente também (lido na Fase 0). O ganho pode estar em outro lugar. Antes de desenhar,
medir na 5.4.2, no servidor principal, numa pasta de dados isolada:

1. Instalação limpa: tempo total, bytes baixados e o piso de rede (bytes ÷ velocidade medida contra o CDN).
2. Abrir o jogo com tudo já instalado: tempo entre clicar em Jogar e a janela do jogo aparecer.
3. Queda de conexão no meio de um arquivo grande (Java, mods maiores): o que se perde.
4. Na próxima atualização do modpack com poucos arquivos trocados, o mesmo tempo do item 2 (fora do portão
   da Fase 0, porque depende de a staff publicar uma).

As metas da tabela abaixo são fechadas com esses números em mãos.

### Desenho

O motor de download nasce assim na Fase 3; não existe uma versão "simples" escrita antes e trocada depois.

| Item | O que muda | Onde pesa |
|---|---|---|
| Hash durante o download | O arquivo é conferido enquanto chega, sem segunda leitura do disco | Instalação limpa |
| Concorrência limitada e conexões reaproveitadas | Uma fila só para distribuição, conteúdo e Java, com limite fixo, HTTP/2 quando o CDN oferecer | Instalação limpa |
| Retomada | Arquivo grande interrompido continua de onde parou (`Range`), com nova tentativa espaçada | Conexão instável |
| Verificação em paralelo | Hash dos arquivos locais em vários núcleos | Jogar com tudo instalado |
| Cache de verificação | Guarda tamanho e data de cada arquivo já conferido; se não mudaram, não refaz o hash | Jogar com tudo instalado |
| Progresso de verdade | A tela de Downloads mostra arquivo, velocidade e tempo restante | Percepção |

**Decisão pendente: cache de verificação.** Com o cache, um arquivo alterado por alguém que preserve tamanho
e data passa sem novo hash ao clicar em Jogar. Recomendo adotar o cache mesmo assim: barrar trapaça é
trabalho do VAC, que confere dentro do jogo, e o botão "Verificar arquivos" do perfil continua refazendo
todos os hashes. Se preferir conferir tudo a cada Jogar, fica só a verificação em paralelo.

**Lado do servidor.** O `launcher.oblyvium.com.br` precisa responder `Range` e manter conexões abertas; sem
isso a retomada e a fila não rendem. Conferido na Fase 0, junto com as medições.

**Contrato.** `LaunchProgress` ganha campos opcionais (`done`, `total`, `speed`, `file`). A 5.x já manda
`done` e `total` no download do Java, então é extensão do que existe.

### Não entra

Reaproveitar arquivos iguais entre perfis e instâncias por link no disco: bibliotecas e assets já ficam em
`common`, compartilhados, e o conteúdo assinado já fica numa loja por hash. Só vira trabalho se a medição
mostrar mods duplicados pesando.

## 3. Revisão da interface

A interface atual (React 19, identidade Forja refinada do `DESIGN.md`) é mantida como base. A revisão
tem spec própria, feita com protótipos visuais, e não começa antes de você dizer quais telas quer rever.

### Já previsto, por causa do Tauri

Estes itens entram na 6.0 porque a troca de webview ou o motor novo os exige:

- **Efeitos por plataforma.** Modo de efeitos reduzidos para o Início quando o webview não segura o
  desfoque com parallax (decidido pela medição da Fase 0).
- **Tela de Downloads.** Passa a mostrar o progresso real da seção 2.
- **Barra de título.** Arrastar, maximizar e encaixar a janela conferidos nos três sistemas
  (`data-tauri-drag-region` no lugar de `-webkit-app-region`); no macOS, decidir entre os botões nativos e os desenhados.
- **Fontes e rolagem.** Conferência visual das telas em WebKit, que renderiza texto e barras de rolagem
  de outro jeito.

### A definir com você

Candidatos que levantei lendo `ui/`; nenhum está aprovado:

- Início: hierarquia entre Jogar, ficha do servidor, notícias e os modpacks dos jogadores.
- Primeiro acesso (`/boas-vindas`): hoje junta login e escolha de servidor numa tela.
- Perfil e instância (`pages/profile.tsx`, `pages/instance.tsx`): as maiores telas, com muitas funções cada.
- Console: leitura de falha e envio de relatório.
- Acessibilidade: contraste, foco visível e uso só pelo teclado, conferidos contra o `DESIGN.md`.

### Quando

Recomendo separar desenho de entrega. O desenho e os protótipos podem andar junto com as fases 2 a 5,
porque a interface roda no navegador com o `mock.ts` e não depende do núcleo em Rust. A entrega das
telas redesenhadas vai na 6.1, depois do corte. Se a 6.0 trouxer núcleo novo e telas novas ao mesmo
tempo, uma queixa no beta não diz qual dos dois quebrou. Os quatro itens "já previstos" são a exceção
e saem na 6.0.

## 4. Ferramentas

Só o que a troca obriga: `cargo fmt`, `cargo clippy` e `cargo test` no CI ao lado do lint e do
typecheck da interface; cache do Rust para o build não gastar a cota de minutos; Playwright com o
`mock.ts` no lugar do `verify-ui.cjs`.

## 5. Ordem

| Item | Fase | Versão |
|---|---|---|
| Ganhos da seção 1 | 1 a 6 | 6.0 |
| Medições de download e do CDN | 0 | antes de tudo |
| Motor de download novo | 3 | 6.0 |
| Progresso real em Downloads | 3 e 5 | 6.0 |
| Efeitos por plataforma, barra de título, conferência em WebKit | 0, 1 e 7 | 6.0 |
| Spec e protótipos da revisão da interface | em paralelo com 2 a 5 | — |
| Telas redesenhadas | depois da 8 | 6.1 |

## 6. Fora

- Assinatura de código (Windows e Apple): os avisos do SmartScreen e do Gatekeeper continuam como hoje.
- Login Microsoft pelo navegador do sistema: continua a janela própria.
- Tokens no cofre do sistema, telemetria de uso, tema claro, launcher Android em Tauri.
