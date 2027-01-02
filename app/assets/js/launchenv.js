/**
 * Prefixos de biblioteca que podem ficar no LD_PRELOAD do jogo: MangoHud, GameMode,
 * overlay da Steam e captura do OBS. É a mesma lista padrão do `preload-nomes` do Vac.
 */
const PRELOAD_ACEITOS = ['libMangoHud', 'libgamemodeauto', 'libgamemode', 'gameoverlayrenderer', 'libobs_glcapture', 'libobs_vkcapture']

/**
 * O ambiente do launcher sem as variáveis de onde a JVM lê opções extras, sem LD_AUDIT
 * e com o LD_PRELOAD só com as bibliotecas da lista, para nada entrar no jogo por fora do launcher.
 *
 * @param {Object.<string, string>} base O ambiente de partida.
 * @param {string | null} chaveDoConteudo A chave do conteúdo cifrado, que o OblyviumImprovements lê.
 * @returns {Object.<string, string>} O ambiente do jogo.
 */
function launchEnv(base = process.env, chaveDoConteudo = null){
    const env = { ...base }
    for(const key of Object.keys(env)){
        if(/^(JAVA_TOOL_OPTIONS|_JAVA_OPTIONS|JDK_JAVA_OPTIONS|LD_AUDIT|OBLYVIUM_CONTEUDO_CHAVE)$/i.test(key)){
            delete env[key]
        } else if(key === 'LD_PRELOAD'){
            const aceitas = env[key].split(/[:\s]+/).filter(e => {
                const nome = e.slice(e.lastIndexOf('/') + 1)
                return e && PRELOAD_ACEITOS.some(p => nome.startsWith(p))
            })
            if(aceitas.length > 0){
                env[key] = aceitas.join(':')
            } else {
                delete env[key]
            }
        }
    }
    if(chaveDoConteudo){
        env.OBLYVIUM_CONTEUDO_CHAVE = chaveDoConteudo
    }
    return env
}

module.exports = { launchEnv, PRELOAD_ACEITOS }
