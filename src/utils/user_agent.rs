use random_user_agent::UserAgent;
use std::sync::{Arc, Mutex};

/// User agent rotator for avoiding anti-scraping measures
pub struct UserAgentRotator {
    user_agents: Arc<Mutex<Vec<String>>>,
    current_index: Arc<Mutex<usize>>,
}

impl UserAgentRotator {
    /// Create a new user agent rotator with default user agents
    pub fn new() -> Self {
        let ua_generator = UserAgent::new();
        
        // Generate a list of random user agents
        let mut user_agents = Vec::new();
        
        // Add some common browsers
        for _ in 0..5 {
            if let Some(ua) = ua_generator.random() {
                user_agents.push(ua.to_string());
            }
        }
        
        // Add default user agent as fallback
        user_agents.push(crate::config::constants::DEFAULT_USER_AGENT.to_string());
        
        Self {
            user_agents: Arc::new(Mutex::new(user_agents)),
            current_index: Arc::new(Mutex::new(0)),
        }
    }
    
    /// Create a new user agent rotator with custom user agents
    pub fn with_user_agents(user_agents: Vec<String>) -> Self {
        Self {
            user_agents: Arc::new(Mutex::new(user_agents)),
            current_index: Arc::new(Mutex::new(0)),
        }
    }
    
    /// Get the next user agent in the rotation
    pub fn next(&self) -> String {
        let user_agents = self.user_agents.lock().unwrap();
        let mut index = self.current_index.lock().unwrap();
        
        let user_agent = user_agents[*index].clone();
        
        // Move to the next user agent
        *index = (*index + 1) % user_agents.len();
        
        user_agent
    }
    
    /// Get a random user agent
    pub fn random(&self) -> String {
        let user_agents = self.user_agents.lock().unwrap();
        let index = rand::random::<usize>() % user_agents.len();
        user_agents[index].clone()
    }
    
    /// Add a new user agent to the rotation
    pub fn add(&self, user_agent: String) {
        let mut user_agents = self.user_agents.lock().unwrap();
        user_agents.push(user_agent);
    }
    
    /// Get the current number of user agents
    pub fn count(&self) -> usize {
        let user_agents = self.user_agents.lock().unwrap();
        user_agents.len()
    }
}

impl Default for UserAgentRotator {
    fn default() -> Self {
        Self::new()
    }
}