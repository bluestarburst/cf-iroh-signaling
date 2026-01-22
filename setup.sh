#!/bin/bash

# setup.sh
set -e

# Default App Name or from Argument
APP_NAME="${1:-iroh-signal-worker}"

echo "🚀 Initializing Iroh Cloudflare Signaling for '$APP_NAME'..."

# 1. Checks
if ! command -v wrangler &> /dev/null; then
    echo "❌ Error: 'wrangler' is not installed. Run: npm install -g wrangler"
    exit 1
fi

if [ ! -f "worker/wrangler.toml" ]; then
    echo "❌ Error: Run this script from the root of the project."
    exit 1
fi

# 2. Login (if needed)
echo "🔑 Checking Cloudflare Auth..."
wrangler whoami || wrangler login

# 3. Update wrangler.toml Name
echo "📝 Updating worker/wrangler.toml..."
# Update Name
sed -i.bak "0,/^name = .*/s//name = \"$APP_NAME\"/" worker/wrangler.toml && rm worker/wrangler.toml.bak

# 4. Generate and Set Secret
if [ -z "$P2P_SECRET" ]; then
    GEN_SECRET=$(openssl rand -hex 32)
    echo "🎲 Generated new P2P_SECRET: $GEN_SECRET"
    echo "⚠️  SAVE THIS SECRET! You need it for your Rust clients."
else
    GEN_SECRET="$P2P_SECRET"
    echo "using provided P2P_SECRET..."
fi

echo "🔒 Uploading secret to Cloudflare..."
echo "$GEN_SECRET" | wrangler secret put P2P_SECRET --name "$APP_NAME" --cwd worker

# 5. Deploy
echo "🚀 Deploying Worker..."
cd worker
npm install

# Deploy and capture output to extract URL
# We use tee to show output to user while capturing it
DEPLOY_OUTPUT=$(wrangler deploy --name "$APP_NAME" 2>&1 | tee /dev/tty)

cd ..

# Extract URL: Look for https://...workers.dev
# The output usually contains: "https://<app>.<subdomain>.workers.dev"
DETECTED_URL=$(echo "$DEPLOY_OUTPUT" | grep -o "https://.*\.workers\.dev" | head -n 1)

if [ -n "$DETECTED_URL" ]; then
    WORKER_URL="$DETECTED_URL"
    echo "✅ Detected Worker URL: $WORKER_URL"
else
    # Fallback to guessing if extraction fails
    echo "⚠️  Could not auto-detect URL from output. Falling back to pattern..."
    WORKER_URL="https://$APP_NAME.<YOUR_SUBDOMAIN>.workers.dev"
fi

echo "---------------------------------------------------"
echo "✅ DEPLOYMENT COMPLETE"
echo "---------------------------------------------------"
echo "Writing .env file..."

echo "CF_WORKER_URL=\"$WORKER_URL\"" > .env
echo "P2P_SECRET=\"$GEN_SECRET\"" >> .env

echo "Writing worker/.dev.vars file for local development..."
echo "P2P_SECRET=\"$GEN_SECRET\"" > worker/.dev.vars

echo "To run your Rust clients, export these variables (loaded in .env):"
echo ""
echo "export CF_WORKER_URL=\"$WORKER_URL\""
echo "export P2P_SECRET=\"$GEN_SECRET\""
echo ""

if [ -z "$DETECTED_URL" ]; then
    echo "⚠️  NOTE: Replace <YOUR_SUBDOMAIN> in .env with your actual Cloudflare Workers subdomain"
    echo "    (shown in the deploy output above, e.g., 'my-subdomain')."
    echo ""
fi
