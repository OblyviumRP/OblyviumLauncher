# Instalador do Windows com a cara do Oblyvium

Aprovado pelo Erick em 2026-12-26 (opção B, com a referência visual que ele enviou depois).

**Objetivo:** o jogador não ver o assistente genérico do Tauri/NSIS.

**Caminhos vistos**
- A: assistente padrão com imagens nossas. Pouco trabalho, continua genérico.
- B (escolhido): janela própria, sem trocar o NSIS do Tauri. Publicação e atualização não mudam.

**Como ficou** (`src-tauri/nsis/`)
- `hooks.nsh` entra pelo `installerHooks`, sem copiar o template do Tauri. Ele troca as macros
  `MUI_PAGE_INSTFILES`, `MUI_UNPAGE_CONFIRM` e `MUI_UNPAGE_INSTFILES` e usa `$PassiveMode`/`$UpdateMode` do template: confira os dois ao subir
  a versão do Tauri CLI.
- Telas: início (pasta, Cancelar, Instalar), progresso (também nas atualizações) e fim (Fechar, Abrir).
- O fundo sai de `art.html`; os textos são controles de verdade, para teclado e leitor de tela.
- Instala por cima da versão anterior sem perguntar. O atalho é sempre criado, como na referência.
- O desinstalador usa a mesma janela. A caixa "Remover dados do programa" do Tauri saiu: ela não
  apagava os dados do launcher, e eles guardam os mundos do jogador.
- Launcher aberto é resolvido antes de começar. O NSIS não avisa quando a instalação para no meio:
  o "✕" se libera, mas o título não muda. Vigiar com um timer do nsDialogs derrubou o instalador.

**Fora:** assinatura de código do Windows, Mac e Linux.
