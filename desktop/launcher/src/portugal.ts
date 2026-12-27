// The catalog is Brazil's. On a PC from Portugal its words are those of Portugal.
const words: [RegExp, string][] = [
  [/\bconfigurações\b/gi, 'definições'], [/\bconfiguração\b/gi, 'definição'],
  [/\btelas\b/gi, 'ecrãs'], [/\btela cheia\b/gi, 'ecrã inteiro'], [/\bna tela\b/gi, 'no ecrã'], [/\bda tela\b/gi, 'do ecrã'],
  [/\bà tela\b/gi, 'ao ecrã'], [/\ba tela\b/gi, 'o ecrã'], [/\btela\b/gi, 'ecrã'],
  [/\barquivos\b/gi, 'ficheiros'], [/\barquivo\b/gi, 'ficheiro'], [/\bmouse\b/gi, 'rato'], [/\busuário\b/gi, 'utilizador'],
  [/\bsalvar\b/gi, 'guardar'], [/\bsalvos\b/gi, 'guardados'], [/\bsalvo\b/gi, 'guardado'], [/\bsalvas\b/gi, 'guardadas'], [/\bsalva\b/gi, 'guardada'],
  [/\bcontroles\b/gi, 'comandos'], [/\bcontrole\b/gi, 'comando'], [/\bseções\b/gi, 'secções'], [/\bseção\b/gi, 'secção'],
  [/\bredefinir\b/gi, 'repor'], [/\brestaurar\b/gi, 'repor'], [/\baplicativos\b/gi, 'programas'], [/\baplicativo\b/gi, 'programa'],
  [/\bdesativada\b/gi, 'desligada'], [/\bativada\b/gi, 'ligada'], [/\bdesativado\b/gi, 'desligado'], [/\bativado\b/gi, 'ligado'],
  [/\bquadros\b/gi, 'imagens'], [/\bengasgos\b/gi, 'quebras'],
  [/\bbaixar\b/gi, 'transferir'], [/\bplaca de vídeo\b/gi, 'placa gráfica'], [/\bregistros\b/gi, 'registos'], [/\bregistro\b/gi, 'registo'],
]

export function portugal(messages: Readonly<Record<string, string>>): Record<string, string> {
  const cased = (from: string, to: string) => from[0] === from[0].toUpperCase() ? to[0].toUpperCase() + to.slice(1) : to
  return Object.fromEntries(Object.entries(messages).map(([key, text]) =>
    [key, words.reduce((said, [from, to]) => said.replace(from, found => cased(found, to)), text)]))
}
