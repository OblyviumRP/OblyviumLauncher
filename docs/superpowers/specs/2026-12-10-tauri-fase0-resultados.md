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
