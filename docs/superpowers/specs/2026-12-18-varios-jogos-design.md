# Vários jogos abertos ao mesmo tempo (6.0)

Aprovado pelo Erick em 2026-12-18 ("Aprovo, pode fazer"). Só no launcher 6.0; a 5.x não muda mais.

## Por quê

O jogador quer jogar um modpack do Oblyvium e, ao mesmo tempo, um modpack seu (Modrinth/CurseForge), ou dois
modpacks seus. Hoje o launcher guarda um jogo só.

## O que muda

- Opção `allowMultipleGames` em Configurações › Launcher, "Abrir mais de um jogo ao mesmo tempo", desligada por
  padrão. Desligada, nada muda.
- Ligada:
  - Jogar com outro jogo aberto funciona se for **outro alvo** (servidor oficial ou modpack do jogador). O mesmo alvo
    de novo: "Esse modpack já está aberto".
  - **Um oficial por vez**: com um servidor oficial aberto, outro oficial é recusado com "Já tem um modpack do
    Oblyvium aberto" (a mesma conta no mesmo servidor derrubaria o primeiro).
  - **Uma preparação por vez**: conferir, baixar e abrir seguem em fila (o `busy` continua único).
  - Trocar o alvo selecionado com jogo aberto é permitido.
  - Encerrar fecha o jogo do alvo selecionado. Cada alvo mostra o próprio estado (Jogar, Preparando, Encerrar).
  - Barra lateral: ponto de "jogando" em cada alvo aberto. Barra de título: o jogo do alvo selecionado, ou o
    primeiro aberto.
  - Console: logs por alvo; mostra os do alvo selecionado.

## Fica igual, de propósito

- Mudar conteúdo (mods, versão, excluir) segue bloqueado com qualquer jogo aberto (`play::hold`).
- Discord mostra o último jogo aberto; volta ao "No launcher" quando o último fecha.
- Relatório de queda: o do jogo que fechou por último (`last_exit`).
- Atualizador não instala com qualquer jogo aberto.
- Trocar de conta segue bloqueado com jogo aberto.

## Abordagens

1. **Mapa de jogos por alvo** (escolhida): `game: Mutex<Option<Game>>` vira `games: Mutex<HashMap<String, Game>>`,
   com a chave = id do alvo; a tela guarda `runs: Record<alvo, Run>`. Cada parte do código pergunta pelo alvo dela.
2. Segundo "slot" só para modpacks do jogador: menos código, mas trava em dois e deixa a regra torta.
3. Processos soltos sem rastrear: Encerrar e relatório deixariam de funcionar.

## Para quem constrói

- Chave do alvo: o id do modpack do jogador (`store::is_id`) ou o id do servidor oficial.
- `stop_game` recebe o alvo; sem alvo, para a preparação em andamento.
- `PlayEvent` não muda: cada Jogar tem o próprio canal.
