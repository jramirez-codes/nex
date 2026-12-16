import Chapter from '../components/Chapter'

/** Copy follows the README's "SSH, built in" section and CHANGELOG.md 0.10.0–0.12.0. */
const POINTS = [
  {
    title: 'Drop it, paste it, done',
    body: 'Files dropped or pasted into an ssh pane are uploaded and their remote paths typed. Files on the host download from the Files pane.',
  },
  {
    title: 'One login',
    body: 'Keys and agents just work. For password hosts, nex offers connection sharing once, and everything rides on that login.',
  },
  {
    title: 'Plain ssh',
    body: 'No wrapper command. A small helper, nex-host, goes in ~/.nex on the host, no root, so agents outlive the pane.',
  },
]

export default function Ssh() {
  return (
    <Chapter
      id="ssh"
      eyebrow="SSH"
      accent="cyan"
      title={['SSH that', 'follows you.']}
      lede={<>Run plain <code>ssh</code>. Splits open on the same server, in the same folder, and Files and Changes work there too.</>}
      clip={{
        name: 'ssh',
        label: 'ssh devbox, then a split right opens on the same host and folder; the Files pane on the host shows a file’s Properties with Download, and Ctrl+G opens a file’s diff in the Changes pane',
      }}
      fallback={{
        name: 'hero',
        label: 'Over ssh, new tabs open on the same server: one with the git Changes pane, another with a file explorer, both on the host',
      }}
      points={POINTS}
    />
  )
}
