-- Holds at most one encrypted clip per channel. Not reachable through the API:
-- the schema isn't exposed, and only the two functions below touch it.
create schema if not exists clipsync;
revoke all on schema clipsync from public;

create table clipsync.latest (
  channel    text primary key check (channel ~ '^[0-9a-f]{64}$'),
  payload    text not null check (length(payload) between 40 and 180000),
  created_at timestamptz not null default now()
);
create index on clipsync.latest (created_at);
alter table clipsync.latest enable row level security;

-- The channel name is a 256-bit value derived from the pairing secret, so knowing it
-- is the authorization. It can't be listed through either function.
create function public.push_clip(channel text, payload text) returns void
language plpgsql security definer set search_path = '' as $$
begin
  delete from clipsync.latest l where l.created_at < now() - interval '10 minutes';
  insert into clipsync.latest as l (channel, payload) values (push_clip.channel, push_clip.payload)
    on conflict on constraint latest_pkey
    do update set payload = excluded.payload, created_at = now();
  perform realtime.send(
    jsonb_build_object('p', push_clip.payload), 'clip', 'clip:' || push_clip.channel, false);
end $$;

create function public.pull_clip(channel text) returns text
language sql stable security definer set search_path = '' as $$
  select l.payload from clipsync.latest l
  where l.channel = pull_clip.channel and l.created_at > now() - interval '10 minutes'
$$;

revoke all on function public.push_clip(text, text), public.pull_clip(text) from public;
grant execute on function public.push_clip(text, text), public.pull_clip(text) to anon, authenticated;
