// Run from the repository root with Node 22+ and a local .env file.
const [name = 'Prime Shark', tag = 'PRME'] = process.argv.slice(2);
const region = (process.env.PRIMER_PREMIER_REGION || 'eu').toLowerCase();
const key = process.env.HENRIK_API_KEY;

async function find() {
  if (!key) throw new Error('Set HENRIK_API_KEY in the root .env file.');
  if (!['eu', 'na', 'ap', 'kr', 'latam', 'br'].includes(region)) throw new Error('Invalid region.');
  const path = [region, name, tag].map(encodeURIComponent).join('/');
  const response = await fetch('https://api.henrikdev.xyz/valorant/v2/premier/teams/' + path, {
    headers: { Authorization: key }, redirect: 'error', signal: AbortSignal.timeout(15000),
  });
  if (!response.ok) throw new Error('Team lookup failed (HTTP ' + response.status + ').');
  const { data, status } = await response.json();
  if (status !== 200 || data?.name?.toLowerCase() !== name.toLowerCase() ||
      data?.tag?.toLowerCase() !== tag.toLowerCase() ||
      !/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/i.test(data?.id)) {
    throw new Error('No exact match. Check the Premier name, tag and region.');
  }
  console.log(data.name + ' #' + data.tag + ' (' + region + '), created ' + data.created_at);
  console.log('If this is your team, add these settings to .env and recreate the API container.');
  console.log('PRIMER_PREMIER_REGION=' + region);
  console.log('PRIMER_PREMIER_TEAM_ID=' + data.id);
}

find().catch(error => {
  console.error(error.message);
  process.exitCode = 1;
});
