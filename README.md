<p align="center">
  <img src="./app/assets/images/OblyviumIcon.png" width="120" height="120" alt="Oblyvium">
</p>

<h1 align="center">Oblyvium Launcher</h1>

<p align="center">
  O launcher oficial do Oblyvium, servidor de Minecraft RP medieval.<br>
  Ele instala o Java, os mods e as atualizações. Você entra com a conta e joga.
</p>

<p align="center">
  <a href="https://oblyvium.com.br/launcher"><img src="https://img.shields.io/github/package-json/v/OblyviumRP/OblyviumLauncher?style=for-the-badge&label=vers%C3%A3o&color=7c3aed" alt="versão"></a>
  <img src="https://img.shields.io/badge/Windows%20%C2%B7%20macOS%20%C2%B7%20Linux-18181e?style=for-the-badge" alt="Windows, macOS e Linux">
  <a href="https://discord.gg/oblyvium"><img src="https://img.shields.io/badge/Discord-5865F2?style=for-the-badge&logo=discord&logoColor=white" alt="Discord"></a>
</p>

<p align="center">
  <a href="https://oblyvium.com.br/launcher"><b>Baixar</b></a>
  &nbsp;·&nbsp;
  <a href="https://oblyvium.com.br">Site</a>
  &nbsp;·&nbsp;
  <a href="https://discord.gg/oblyvium">Discord</a>
</p>

<p align="center">
  <img src="./ui/src/assets/scene/jormungandr.webp" alt="Jörmungandr, a arte de fundo da tela de Início do launcher">
</p>

## Instalar e jogar

1. Acesse [oblyvium.com.br/launcher](https://oblyvium.com.br/launcher) e baixe o instalador correspondente ao seu sistema.
2. Abra o aplicativo e escolha uma conta Microsoft ou o modo offline. Para trocar de conta depois, use o menu de contas.
3. Clique em **Jogar**. O launcher procura uma versão compatível do Java, prepara o modpack e verifica os arquivos necessários. Acompanhe o andamento em **Downloads**.

| Sistema | Arquivo |
| --- | --- |
| Windows x64 | `Oblyvium-Launcher-setup-VERSÃO.exe` |
| macOS Intel | `Oblyvium-Launcher-setup-VERSÃO-x64.dmg` |
| macOS Apple Silicon | `Oblyvium-Launcher-setup-VERSÃO-arm64.dmg` |
| Linux x64 | `Oblyvium-Launcher-setup-VERSÃO.AppImage` |

Os instaladores ainda não são assinados. O Windows e o macOS podem pedir confirmação na primeira execução. Confira a origem do arquivo antes de prosseguir.

## Atualizações e arquivos pessoais

Quando há uma nova versão do aplicativo, o botão **Jogar** pede a atualização. A instalação começa depois do clique. O launcher gerencia o Java necessário para o jogo, inclusive o Java 25 para Minecraft 26 em diante.

O modpack oficial usa uma pasta estável entre versões. O launcher recupera arquivos obrigatórios ausentes ou corrompidos e preserva as configurações pessoais.

## Onde encontrar cada recurso

| Tela | Para que serve |
| --- | --- |
| **Início** | Jogar, ler notícias e conferir jogadores, latência e versão do servidor |
| **Descobrir** | Buscar mods, pacotes de recursos e shaders compatíveis no Modrinth e no CurseForge |
| **Perfil** | Gerenciar mods opcionais, consultar capturas e `latest.log` ou verificar os arquivos |
| **Skins** | Visualizar a skin e a capa em 3D e organizar a biblioteca local |
| **Downloads** | Acompanhar o Java, os arquivos do jogo e a atualização do launcher |
| **Console** | Filtrar a saída do jogo por nível e localizar o relatório de falha |
| **Configurações** | Ajustar memória, janela, idioma, contas e atualizações |

A interface está disponível em português, inglês e espanhol. O launcher é exclusivo do Oblyvium e usa o modpack oficial do servidor.

### Dúvidas frequentes

**O launcher do Oblyvium é seguro?**  
O launcher é desenvolvido e mantido pela equipe do Oblyvium e tem [código-fonte aberto no GitHub](https://github.com/OblyviumRP/OblyviumLauncher), permitindo que qualquer pessoa inspecione seu funcionamento. Isso não é uma garantia absoluta de segurança.

Atualmente, os instaladores não possuem assinatura de código. Por isso, o Windows pode exibir um alerta de segurança; esse aviso, por si só, não significa que o programa contém vírus.

Baixe sempre pela [página oficial do Oblyvium](https://oblyvium.com.br/launcher). Se o antivírus acusar uma ameaça ou você tiver dúvidas sobre o arquivo, não prossiga com a instalação: entre em contato com a equipe pelo [suporte oficial](https://discord.gg/oblyvium).

**O jogo fechou durante a abertura. Onde vejo o erro?**  
Abra **Console** e consulte o relatório de falha. Em **Perfil**, confira o `latest.log` e a verificação dos arquivos. Se precisar de ajuda, procure a equipe no [Discord](https://discord.gg/oblyvium).

**Por que um mod abre o site do CurseForge?**  
Alguns autores exigem que o download seja feito pelo site. Nesses casos, o launcher direciona você para a página do projeto.

## Executar a partir do código

O aplicativo usa Electron e Node.js 22. A interface em React e TypeScript tem dependências próprias na pasta [ui](ui). Na raiz do repositório, use uma versão atual da série 22 do Node.js e npm.

```sh
npm ci
npm run ui:ci
npm run ui:build
npm start
```

| Comando | O que conferir |
| --- | --- |
| `npm test` | Testes do launcher com o executor do Node.js |
| `npm run lint` | Análise estática do código |
| `npm run ui:dev` | Interface no servidor de desenvolvimento do Vite |
| `npm run ui:verify` | Build e verificação da interface no Electron |

Para entender a divisão do projeto, comece pelo [processo principal](index.js), pela [interface](ui/src) e pelos [testes](test).

## Créditos e licença

O código é público para que qualquer jogador possa examinar o funcionamento do aplicativo. O Oblyvium Launcher é um fork do [Helios Launcher](https://github.com/dscalzi/HeliosLauncher), de Daniel Scalzi. A [licença MIT](LICENSE.txt) acompanha o projeto original.
