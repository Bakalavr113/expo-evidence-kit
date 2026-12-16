const { withGradleProperties, withPodfileProperties } = require('expo/config-plugins');

const key = 'evidencekit.reranker';

// `reranker: true` links ONNX Runtime for on-device answer verification. It is off by
// default because the runtime adds to the app size. Run `expo prebuild` after a change.
module.exports = function withEvidenceKit(config, { reranker = false } = {}) {
  const value = String(reranker === true);
  config = withPodfileProperties(config, (mod) => {
    mod.modResults[key] = value;
    return mod;
  });
  return withGradleProperties(config, (mod) => {
    mod.modResults = mod.modResults.filter((item) => item.key !== key);
    mod.modResults.push({ type: 'property', key, value });
    return mod;
  });
};
