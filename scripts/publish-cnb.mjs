const { CNB_BRANCH: tag, CNB_TOKEN: token } = process.env
if (!tag || !token) throw new Error('缺少 CNB_BRANCH 或 CNB_TOKEN')
const base = 'https://api.cnb.cool/laolaolulu/debug-comm/-/releases'
async function api(url, method = 'GET', data) {
  const target = new URL(url, base)
  if (target.origin !== new URL(base).origin) throw new Error('无效的 CNB API 地址')
  const response = await fetch(target, {
    method,
    headers: {
      Authorization: `Bearer ${token}`,
      Accept: 'application/json',
      'Content-Type': 'application/json'
    },
    body: JSON.stringify(data)
  })
  if (method === 'GET' && response.status === 404) return null
  if (!response.ok) throw new Error(`CNB ${method} ${response.status}: ${await response.text()}`)
  return response
}

const repo = 'laolaolulu/debug-comm'
const github = `https://github.com/${repo}/releases/download/${encodeURIComponent(tag)}/`
const cnb = `https://cnb.cool/${repo}/-/releases/download/${encodeURIComponent(tag)}/`
async function download(url) {
  const response = await fetch(url)
  if (!response.ok) throw new Error(`下载失败 ${response.status} ${url}`)
  return Buffer.from(await response.arrayBuffer())
}

const manifest = JSON.parse(await download(github + 'latest.json'))
if (tag !== 'v' + manifest.version) throw new Error('更新清单版本不匹配')
const files = new Set()
for (const item of Object.values(manifest.platforms)) {
  const name = item.url.slice(github.length)
  if (!item.signature || !item.url.startsWith(github) || !/^[\w.-]+\.(exe|deb|app\.tar\.gz)$/.test(name)) {
    throw new Error(`无效的更新包或签名 ${item.url}`)
  }
  files.add(name)
  item.url = cnb + name
}
for (const key of ['linux-x86_64', 'windows-x86_64', 'darwin-aarch64']) {
  if (!manifest.platforms[key]) throw new Error(`缺少平台 ${key}`)
}
files.add(`debug-comm_${manifest.version}_aarch64.dmg`)

const existing = await api(`${base}/tags/${encodeURIComponent(tag)}`)
const release = await (existing ?? await api(base, 'POST', {
  tag_name: tag, name: tag, draft: false, prerelease: tag.includes('-')
})).json()
for (const name of [...files, 'latest.json']) {
  const body = name === 'latest.json' ? Buffer.from(JSON.stringify(manifest)) : await download(github + name)
  const upload = await api(`${base}/${release.id}/asset-upload-url`, 'POST', {
    asset_name: name, size: body.length, overwrite: true
  })
  const { upload_url, verify_url } = await upload.json()
  const result = await fetch(upload_url, { method: 'PUT', body })
  if (!result.ok) throw new Error(`${name} 上传失败 HTTP ${result.status}`)
  await api(verify_url, 'POST')
  console.log(`${tag} 已上传 ${name}`)
}
