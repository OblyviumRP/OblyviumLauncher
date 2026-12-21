// Lista os textos passados para t()/tn() (e outros pontos que viram t() depois)
// e falha se algum não tiver tradução em en.ts ou es.ts.
// Uso: npm run i18n:check   (--list imprime todas as chaves)
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const src = fileURLToPath(new URL('../src', import.meta.url))

function files(dir) {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) return name === 'i18n' ? [] : files(p)
    return /\.tsx?$/.test(name) ? [p] : []
  })
}

const STR = String.raw`'((?:[^'\\]|\\.)*)'`
const patterns = [
  new RegExp(String.raw`\bt\(\s*${STR}`, 'g'),
  new RegExp(String.raw`\btn\([^,]+,\s*${STR}\s*,\s*${STR}`, 'g'),
  new RegExp(String.raw`new UserError\(\s*${STR}\s*,\s*${STR}`, 'g'),
  new RegExp(String.raw`(?:asUserError|showError|instanceError)\([^,]+,\s*${STR}`, 'g'),
  new RegExp(String.raw`\b(?:label|hint):\s*${STR}`, 'g'),
  new RegExp(String.raw`^\s+[A-Z_]+:\s*${STR},?$`, 'gm'),
  new RegExp(String.raw`\brethrow\(\s*${STR}`, 'g'),
  new RegExp(String.raw`message:\s*${STR}`, 'g'),
]

// Textos que chegam de fora do código da interface e passam por t():
// status do en_US.toml usados pelo launchservice, ícones de perfil e o perfil padrão.
const external = [
  'O modpack tem arquivos demais ou é grande demais e foi recusado.', 'O modpack tem um arquivo que não dá para conferir e foi recusado.',
  'A resposta da Microsoft não é deste login. Tente entrar de novo.',
  'Esse modpack já está aberto.',
  'Já tem um modpack do Oblyvium aberto. Feche ele antes de abrir outro.',
  'Aguarde..', 'Verificando informações do sistema..', 'Preparando Download do Java..', 'Extraindo Java', 'Java Instalado!',
  'Carregando informações do servidor..', 'Validando integridade dos arquivos..', 'Baixando arquivos..', 'Preparando para iniciar..',
  'Iniciando o jogo..', 'Erro Durante o Lançamento', 'Tente de novo. Se continuar, envie o relatório para a staff.', 'Erro Fatal',
  'Não foi possível carregar o índice de distribuição. Tente de novo. Se continuar, envie o relatório para a staff.',
  'Algo deu errado. Tente de novo; se continuar, envie o relatório para a staff.',
  'Erro Durante o Download do Java', 'Falha ao encontrar uma distribuição OpenJDK.',
  'O JDK baixado possui hash inválido, o arquivo pode estar corrompido.', 'Erro Durante a Verificação de Arquivos',
  'Erro Durante o Download de Arquivos', 'Entre em uma conta antes de jogar.', 'Não foi possível verificar atualizações.',
  'Espada', 'Escudo', 'Machado', 'Arco', 'Picareta', 'Livro', 'Poção', 'Coroa', 'Padrão',
  'Aviso', 'Concluído', 'Atenção', 'Erro', 'Mod', 'Resource pack', 'Shader',
  'Carregando a versão do Minecraft', 'Conferindo os arquivos do jogo', 'Instalando o Forge ({n}/{total})',
  'Baixando os arquivos do modpack', 'Copiando as configurações do modpack',
  'Não foi possível trocar a versão', 'Não foi possível voltar a versão', 'Não há versão anterior',
  'Este modpack não tem uma versão anterior para voltar.', 'Faltam arquivos', 'Baixe os arquivos que faltam do modpack antes de jogar.',
  'Troca não terminou', 'A troca de versão do modpack não terminou. Cancele a troca na página do modpack.',
  'Feche o jogo antes de trocar a versão do modpack.', 'Feche o jogo antes de voltar a versão do modpack.',
  'Fazendo backup do modpack', 'Trocando os arquivos do modpack', 'O modpack ainda está sendo instalado ou trocado de versão.',
  'Disponível só no 6.0', 'Não foi possível listar as versões',
  'Feche o jogo ou espere a troca de versão terminar antes de cancelar.',
  'A versão instalada não existe mais na fonte. Reinstale o modpack para trocar de versão.',
  'Modpacks de {loader} ainda não são suportados. Use Fabric, Forge ou vanilla.',
  'Modpacks de {loader} ainda não são suportados. Use Fabric, Forge, NeoForge ou vanilla.',
  // Erros e status que chegam prontos do Rust.
  'Este modpack foi apagado.',
  'Este servidor não está mais na distribuição.',
  'A sessão da conta expirou. Entre de novo com a Microsoft para jogar.',
  'Versão indisponível',
  'Não foi possível baixar as informações desta versão. Verifique a conexão e tente de novo.',
  'Feche o jogo antes de excluir o perfil.',
  'Feche o jogo antes de trocar a versão ou a predefinição.',
  'Feche o jogo e outros programas que usam a pasta e tente de novo.',
  'Não foi possível adicionar os arquivos',
  'Não foi possível compartilhar o log',
  'Pasta inválida',
  'Não foi possível montar o relatório.',
  'Não foi possível enviar o relatório. Confira a internet e tente de novo.',
  'Não foi possível cancelar',
  'Não foi possível carregar os modpacks',
  'Não foi possível conferir os downloads',
  'Não foi possível excluir o modpack',
  'Pasta Downloads não encontrada.',
  'Versão inválida.',
  'Erro no login da Microsoft',
  'Falha na atualização do launcher',
  'Não foi possível falar com o Oblyvium agora. Tente de novo em instantes.',
  'Baixando as texturas do Oblyvium',
  'Baixando o conteúdo do Oblyvium',
  // Erros do convite do beta 6.0 (index.js, tauribeta.js).
  'O instalador do beta não passou na conferência. Tente de novo mais tarde.', 'Não foi possível baixar o beta. Tente de novo mais tarde.',
  'O beta não está disponível para este sistema.', 'O beta já está sendo baixado.',
]

const keys = new Set(external)
for (const f of files(src)) {
  const text = readFileSync(f, 'utf8')
  for (const re of patterns) for (const m of text.matchAll(re)) for (const k of m.slice(1)) if (k) keys.add(k.replace(/\\'/g, "'"))
}

const { en } = await import(new URL('../src/i18n/en.ts', import.meta.url))
const { es } = await import(new URL('../src/i18n/es.ts', import.meta.url))

// Siglas e nomes que são iguais em todos os idiomas.
const same = /^(Info|Logs|Modpacks?|Microsoft|Mojang|Java|Skins?|Shaders|Resource packs|Mods|Slim|Discord Rich Presence|Oblyvium Launcher|Mod|Shader|Resource pack|offline|Offline|Modrinth|CurseForge)$/
const sorted = [...keys].filter((k) => /[A-Za-zÀ-ú]/.test(k) && !same.test(k)).sort()
if (process.argv.includes('--list')) {
  console.log(JSON.stringify(sorted, null, 1))
  process.exit(0)
}
let missing = 0
for (const [name, dict] of [['en', en], ['es', es]]) {
  const miss = sorted.filter((k) => !(k in dict))
  missing += miss.length
  for (const k of miss) console.log(`${name}: falta ${JSON.stringify(k)}`)
  const unused = Object.keys(dict).filter((k) => !keys.has(k))
  for (const k of unused) console.log(`${name}: não usada ${JSON.stringify(k)}`)
}
console.log(`${sorted.length} textos, ${missing} traduções faltando`)
process.exit(missing ? 1 : 0)
